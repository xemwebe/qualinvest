use crate::account::{AccountOption, get_accounts};
use crate::transactions::{
    TransactionDisplay, TransactionFilter, TransactionView, delete_transaction, get_transactions,
    insert_transaction, update_transaction, upload_transaction_files,
};
use leptos::prelude::*;
use leptos::task::spawn_local;
use leptos::wasm_bindgen::JsCast;

/// Number of rows per page until the window has been measured (and on the server)
const DEFAULT_PAGE_SIZE: usize = 15;
/// A page never gets smaller than this, even in a very small window
const MIN_PAGE_SIZE: usize = 5;
/// Height of a single-line table row in px, used until a real row has been measured
const DEFAULT_ROW_HEIGHT: f64 = 41.0;
/// Space below the pager (padding of <main>) and some slack in px
const BOTTOM_RESERVE: f64 = 56.0;

#[component]
pub fn TransactionsTable(
    user_id: i32,
    selected_account_id: ReadSignal<Option<i32>>,
    set_selected_account_id: WriteSignal<Option<i32>>,
) -> impl IntoView {
    let (editing_id, set_editing_id) = signal::<Option<i32>>(None);
    let (next_id, set_next_id) = signal(-1);
    let (reload_trigger, set_reload_trigger) = signal(0);
    let (upload_status, set_upload_status) = signal::<Option<String>>(None);
    let (error_message, set_error_message) = signal::<Option<String>>(None);
    let file_input_ref = NodeRef::<leptos::html::Input>::new();
    let tbody_ref = NodeRef::<leptos::html::Tbody>::new();
    let pager_ref = NodeRef::<leptos::html::Div>::new();
    let (page, set_page) = signal(0usize);
    let (page_size, set_page_size) = signal(DEFAULT_PAGE_SIZE);

    // Create a resource that reloads when selected_account_id or reload_trigger changes
    let transactions_resource = Resource::new(
        move || (selected_account_id.get(), reload_trigger.get()),
        move |(account_id, _)| async move {
            if let Some(account_id) = account_id {
                get_transactions(TransactionFilter {
                    user_id: user_id as u32,
                    account_id,
                })
                .await
            } else {
                Err(ServerFnError::new("No Account selected".to_string()))
            }
        },
    );

    let table_data = move || {
        transactions_resource
            .get()
            .and_then(|result| result.ok())
            .map(|signal| signal.get())
            .unwrap_or_default()
    };

    // Local state for managing new rows before they're saved
    let (pending_new_rows, set_pending_new_rows) = signal::<Vec<TransactionView>>(Vec::new());
    // Track deleted transaction IDs to remove them from the UI immediately
    let (deleted_ids, set_deleted_ids) = signal::<Vec<i32>>(Vec::new());

    // Combine persisted data with pending new rows, filtering out deleted ones
    let combined_data = move || {
        let deleted = deleted_ids.get();
        let mut data: Vec<_> = table_data()
            .into_iter()
            .filter(|row| !deleted.contains(&row.id))
            .collect();
        data.extend(pending_new_rows.get());
        data
    };

    // Pagination: only the rows of the current page are rendered
    let total_rows = Memo::new(move |_| combined_data().len());
    let total_pages = Memo::new(move |_| total_rows.get().div_ceil(page_size.get()).max(1));
    // The stored page may be out of range, e.g. after deleting the last row of the last page
    let current_page = Memo::new(move |_| page.get().min(total_pages.get() - 1));
    let visible_rows = move || {
        let size = page_size.get();
        combined_data()
            .into_iter()
            .skip(current_page.get() * size)
            .take(size)
            .collect::<Vec<_>>()
    };
    // Computed outside of view! to keep comparison operators out of the macro's attribute parser
    let on_first_page = move || current_page.get() == 0;
    let on_last_page = move || current_page.get() + 1 >= total_pages.get();
    let page_info = move || {
        let total = total_rows.get();
        if total == 0 {
            "No transactions".to_string()
        } else {
            let first = current_page.get() * page_size.get() + 1;
            let last = (first + page_size.get() - 1).min(total);
            format!("Transactions {first}\u{2013}{last} of {total}")
        }
    };

    // Choose the page size such that the rows of a page just fit into the window
    // below the table header and above the pager. The height of a single-line row is
    // measured from the rendered rows (rows with long notes may be higher, editing rows
    // are ignored). It depends on the font size and is therefore re-measured on resize.
    let row_height = StoredValue::new(DEFAULT_ROW_HEIGHT);
    let recalc_page_size = move || {
        let (Some(tbody), Some(window)) = (tbody_ref.get_untracked(), web_sys::window()) else {
            return;
        };
        let window_height = window
            .inner_height()
            .ok()
            .and_then(|h| h.as_f64())
            .unwrap_or(0.0);
        let table_top = tbody.get_bounding_client_rect().top() + window.scroll_y().unwrap_or(0.0);

        let rows = tbody.children();
        let mut single_line = f64::MAX;
        for i in 0..rows.length() {
            if let Some(row) = rows.item(i)
                && !row.class_name().split_whitespace().any(|c| c == "editing")
            {
                single_line = single_line.min(row.get_bounding_client_rect().height());
            }
        }
        if single_line.is_finite() && single_line > 10.0 {
            row_height.set_value(single_line);
        }

        let pager_height = pager_ref
            .get_untracked()
            .map(|p| p.get_bounding_client_rect().height() + 24.0)
            .unwrap_or(48.0);
        let available = window_height - table_top - pager_height - BOTTOM_RESERVE;
        let rows_that_fit = (available / row_height.get_value()).floor().max(0.0) as usize;
        let new_size = rows_that_fit.max(MIN_PAGE_SIZE);
        if new_size != page_size.get_untracked() {
            set_page_size.set(new_size);
        }
    };

    // (Re-)measure after the DOM has been updated: when data is loaded or the content above
    // the table changes its height
    Effect::new(move |_| {
        let _ = transactions_resource.get();
        let _ = error_message.get();
        let _ = upload_status.get();
        let _ = pending_new_rows.get();
        request_animation_frame(recalc_page_size);
    });
    let resize_handle = window_event_listener(leptos::ev::resize, move |_| recalc_page_size());
    on_cleanup(move || resize_handle.remove());

    // Start with the first page when another account is selected
    Effect::new(move |_| {
        let _ = selected_account_id.get();
        set_page.set(0);
    });

    let add_new_row = move |_| {
        let new_id = next_id.get();
        let account_id = selected_account_id.get().unwrap_or(-1);
        let new_row = TransactionView {
            id: new_id,
            group_id: None,
            asset_id: None,
            asset_name: None,
            position: None,
            trans_type: String::new(),
            cash_amount: 0.0,
            cash_currency: "EUR".to_string(),
            cash_date: String::new(),
            note: None,
            account_id,
            state: TransactionDisplay::Edit,
        };

        set_pending_new_rows.update(|rows| rows.push(new_row));
        set_editing_id.set(Some(new_id));
        set_next_id.set(new_id - 1);
        // New rows are appended at the end of the table, so show the last page
        set_page.set((combined_data().len() - 1) / page_size.get_untracked());
    };

    let trigger_file_select = move |_| {
        if let Some(input) = file_input_ref.get() {
            input.click();
        }
    };

    let on_files_selected = move |ev: leptos::ev::Event| {
        let input = ev
            .target()
            .and_then(|t| t.dyn_into::<web_sys::HtmlInputElement>().ok());
        if let Some(input) = input {
            let mut file_names = Vec::new();
            if let Some(files) = input.files() {
                for i in 0..files.length() {
                    if let Some(file) = files.item(i) {
                        file_names.push(file.name());
                    }
                }
            }
            // Reset the input so selecting the same file(s) again still triggers change
            input.set_value("");

            if file_names.is_empty() {
                return;
            }

            set_upload_status.set(Some("Uploading…".to_string()));
            spawn_local(async move {
                match upload_transaction_files(file_names).await {
                    Ok(msg) => set_upload_status.set(Some(msg)),
                    Err(e) => set_upload_status.set(Some(format!("Upload failed: {}", e))),
                }
            });
        }
    };

    view! {
        <div class="transactions-page">
        <div class="account-selector">
            <label for="account-select">"Select Account: "</label>
            <Suspense fallback=|| view! { <p>"Loading accounts..."</p> }>
                <Await future=get_accounts()
                    let:accounts
                >
                    {
                        let account_list = accounts.clone();
                        view! {
                            <select
                                id="account-select"
                                on:change=move |ev| {
                                    let value = event_target_value(&ev);
                                    if let Ok(account_id) = value.parse::<i32>() {
                                        set_selected_account_id.set(Some(account_id));
                                    } else {
                                        set_selected_account_id.set(None);
                                    }
                                }
                            >
                                <option value="">"-- Select an account --"</option>
                                <For
                                    each=move || account_list.clone().unwrap_or_default()
                                    key=|account| account.id
                                    children=move |account: AccountOption| {
                                        view! {
                                            <option value=account.id>{account.display_name()}</option>
                                        }
                                    }
                                />
                            </select>
                        }
                    }
                </Await>
            </Suspense>
        </div>
        <div class="top-button">
            <button class="button" on:click=trigger_file_select>
                "Upload"
            </button>
            <input
                type="file"
                multiple
                accept=".pdf"
                style="display: none"
                node_ref=file_input_ref
                on:change=on_files_selected
            />
            <img class="icon" width=25 src="plus.svg" on:click=add_new_row />
        </div>
        {move || {
            upload_status.get().map(|msg| view! {
                <p class="upload-status">{msg}</p>
            })
        }}
        {move || {
            error_message.get().map(|msg| view! {
                <p class="error">{msg}</p>
            })
        }}
        <table class="table transactions-table">
            <thead>
                <tr>
                    <th class="header-cell">"Group ID"</th>
                    <th class="header-cell">"Asset Name"</th>
                    <th class="header-cell">"Position"</th>
                    <th class="header-cell">"Trans Type"</th>
                    <th class="header-cell">"Cash Amount"</th>
                    <th class="header-cell">"Cash Currency"</th>
                    <th class="header-cell">"Cash Date"</th>
                    <th class="header-cell note">"Note"</th>
                    <th class="header-cell">"Actions"</th>
                </tr>
            </thead>
            <tbody node_ref=tbody_ref>
                <For
                    each=visible_rows
                    key=|row| row.id
                    children=move |row| {
                        view! {
                            <EditableTransactionRow
                                row=row
                                editing_id=editing_id
                                set_editing_id=set_editing_id
                                set_reload_trigger=set_reload_trigger
                                set_pending_new_rows=set_pending_new_rows
                                set_deleted_ids=set_deleted_ids
                                set_error_message=set_error_message
                                user_id=user_id
                            />
                        }
                    }
                />
            </tbody>
        </table>
        <div class="pager" node_ref=pager_ref>
            <button
                class="button"
                title="First page"
                disabled=on_first_page
                on:click=move |_| set_page.set(0)
            >
                "\u{00ab}"
            </button>
            <button
                class="button"
                title="Previous page"
                disabled=on_first_page
                on:click=move |_| set_page.set(current_page.get().saturating_sub(1))
            >
                "\u{2039} Prev"
            </button>
            <label for="page-select">"Page"</label>
            <select
                id="page-select"
                on:change=move |ev| {
                    if let Ok(p) = event_target_value(&ev).parse::<usize>() {
                        set_page.set(p);
                    }
                }
            >
                <For
                    each=move || 0..total_pages.get()
                    key=|p| *p
                    children=move |p| {
                        view! {
                            <option value=p.to_string() prop:selected=move || p == current_page.get()>
                                {p + 1}
                            </option>
                        }
                    }
                />
            </select>
            <span>"of " {move || total_pages.get()}</span>
            <button
                class="button"
                title="Next page"
                disabled=on_last_page
                on:click=move |_| set_page.set(current_page.get() + 1)
            >
                "Next \u{203a}"
            </button>
            <button
                class="button"
                title="Last page"
                disabled=on_last_page
                on:click=move |_| set_page.set(total_pages.get() - 1)
            >
                "\u{00bb}"
            </button>
            <span class="pager-info">{page_info}</span>
        </div>
        </div>
    }
}

#[component]
fn EditableTransactionRow(
    row: TransactionView,
    editing_id: ReadSignal<Option<i32>>,
    set_editing_id: WriteSignal<Option<i32>>,
    set_reload_trigger: WriteSignal<i32>,
    set_pending_new_rows: WriteSignal<Vec<TransactionView>>,
    set_deleted_ids: WriteSignal<Vec<i32>>,
    set_error_message: WriteSignal<Option<String>>,
    user_id: i32,
) -> impl IntoView {
    let row_id = row.id;
    let (edit_group_id, set_edit_group_id) = signal(row.group_id);
    let (edit_asset_name, set_edit_asset_name) = signal(row.asset_name.clone());
    let (edit_position, set_edit_position) = signal(row.position);
    let (edit_trans_type, set_edit_trans_type) = signal(row.trans_type.clone());
    let (edit_cash_amount, set_edit_cash_amount) = signal(row.cash_amount);
    let (edit_cash_currency, set_edit_cash_currency) = signal(row.cash_currency.clone());
    let (edit_cash_date, set_edit_cash_date) = signal(row.cash_date.clone());
    let (edit_note, set_edit_note) = signal(row.note.clone());
    let (edit_account_id, _set_edit_account_id) = signal(row.account_id);

    let is_editing = move || editing_id.get() == Some(row_id);
    view! {
        <tr class:editing=is_editing>
            <Show
                when=is_editing
                fallback=move || {
                    view! {
                            <td class="cell">{edit_group_id}</td>
                            <td class="cell">{edit_asset_name}</td>
                            <td class="cell">{edit_position}</td>
                            <td class="cell">{edit_trans_type}</td>
                            <td class="cell">{edit_cash_amount}</td>
                            <td class="cell">{edit_cash_currency}</td>
                            <td class="cell">{edit_cash_date}</td>
                            <td class="cell note">{edit_note}</td>
                            <td class="button-cell">
                                <img
                                    class="icon"
                                    width=25
                                    src="locked.svg"
                                    on:click=move |_| {
                                        set_editing_id.set(Some(row_id));
                                    }
                                />
                                <img
                                    class="icon"
                                    width=25
                                    src="cross.svg"
                                    on:click=move |_| {
                                        let transaction_id = row_id;
                                        if transaction_id > 0 {
                                            // Delete persisted transaction
                                            spawn_local(async move {
                                                match delete_transaction(transaction_id, user_id).await {
                                                    Ok(_) => {
                                                        log::info!("Transaction deleted successfully");
                                                        set_error_message.set(None);
                                                        // Remove the row from UI immediately
                                                        set_deleted_ids.update(|ids| ids.push(transaction_id));
                                                    }
                                                    Err(e) => {
                                                        log::error!("Failed to delete transaction: {}", e);
                                                        set_error_message.set(Some(format!("Failed to delete transaction: {}", e)));
                                                    }
                                                }
                                            });
                                        } else {
                                            // Delete pending new row
                                            set_pending_new_rows.update(|rows| {
                                                rows.retain(|r| r.id != transaction_id);
                                            });
                                        }
                                        set_editing_id.set(None);
                                    }
                                />
                            </td>
                    }
                }
            >
                <td class="cell edit">
                    <input
                        type="number"
                        class="input"
                        prop:value=move || edit_group_id.get().map(|id| id.to_string()).unwrap_or_default()
                        on:input=move |ev| {
                            let value = event_target_value(&ev);
                            set_edit_group_id.set(if value.is_empty() { None } else { value.parse().ok() });
                        }
                    />
                </td>
                <td class="cell edit">
                    <input
                        type="text"
                        class="input"
                        prop:value=move || edit_asset_name.get().unwrap_or_default()
                        on:input=move |ev| {
                            let value = event_target_value(&ev);
                            set_edit_asset_name.set(if value.is_empty() { None } else { Some(value) });
                        }
                    />
                </td>
                <td class="cell edit">
                    <input
                        type="number"
                        step="any"
                        class="input"
                        prop:value=move || edit_position.get().map(|p| p.to_string()).unwrap_or_default()
                        on:input=move |ev| {
                            let value = event_target_value(&ev);
                            set_edit_position.set(if value.is_empty() { None } else { value.parse().ok() });
                        }
                    />
                </td>
                <td class="cell edit">
                    <input
                        type="text"
                        class="input"
                        prop:value=edit_trans_type
                        on:input=move |ev| set_edit_trans_type.set(event_target_value(&ev))
                    />
                </td>
                <td class="cell edit">
                    <input
                        type="number"
                        step="any"
                        class="input"
                        prop:value=edit_cash_amount
                        on:input=move |ev| {
                            if let Ok(amount) = event_target_value(&ev).parse::<f64>() {
                                set_edit_cash_amount.set(amount);
                            }
                        }
                    />
                </td>
                <td class="cell edit">
                    <input
                        type="text"
                        class="input"
                        prop:value=edit_cash_currency
                        on:input=move |ev| set_edit_cash_currency.set(event_target_value(&ev))
                    />
                </td>
                <td class="cell edit">
                    <input
                        type="date"
                        class="input"
                        prop:value=edit_cash_date
                        on:input=move |ev| set_edit_cash_date.set(event_target_value(&ev))
                    />
                </td>
                <td class="cell edit note">
                    <input
                        type="text"
                        class="input"
                        prop:value=move || edit_note.get().unwrap_or_default()
                        on:input=move |ev| {
                            let value = event_target_value(&ev);
                            set_edit_note.set(if value.is_empty() { None } else { Some(value) });
                        }
                    />
                </td>
                <td class="button-cell">
                    <img
                        class="icon"
                        width=25
                        src="check.svg"
                        on:click=move |_| {
                            let updated_row = TransactionView {
                                id: row_id,
                                group_id: edit_group_id.get(),
                                asset_id: row.asset_id,
                                asset_name: edit_asset_name.get(),
                                position: edit_position.get(),
                                trans_type: edit_trans_type.get(),
                                cash_amount: edit_cash_amount.get(),
                                cash_currency: edit_cash_currency.get(),
                                cash_date: edit_cash_date.get(),
                                note: edit_note.get(),
                                account_id: edit_account_id.get(),
                                state: TransactionDisplay::View,
                            };

                            if row_id > 0 {
                                // Update existing transaction
                                let transaction_to_update = updated_row.clone();
                                spawn_local(async move {
                                    match update_transaction(transaction_to_update, user_id).await {
                                        Ok(_) => {
                                            log::info!("Transaction updated successfully");
                                            set_error_message.set(None);
                                            set_reload_trigger.update(|v| *v += 1);
                                        }
                                        Err(e) => {
                                            log::error!("Failed to update transaction: {}", e);
                                            set_error_message.set(Some(format!("Failed to update transaction: {}", e)));
                                        }
                                    }
                                });
                            } else {
                                // Insert new transaction
                                let transaction_to_insert = updated_row.clone();
                                spawn_local(async move {
                                    match insert_transaction(transaction_to_insert, user_id).await {
                                        Ok(_new_id) => {
                                            log::info!("Transaction inserted successfully with id {}", _new_id);
                                            set_error_message.set(None);
                                            // Remove from pending and reload persisted data
                                            set_pending_new_rows.update(|rows| {
                                                rows.retain(|r| r.id != row_id);
                                            });
                                            set_reload_trigger.update(|v| *v += 1);
                                        }
                                        Err(e) => {
                                            log::error!("Failed to insert transaction: {}", e);
                                            set_error_message.set(Some(format!("Failed to insert transaction: {}", e)));
                                        }
                                    }
                                });
                            }
                            set_editing_id.set(None);
                        }
                    />
                    <img
                        class="icon"
                        width=25
                        src="unlocked.svg"
                        on:click=move |_| {
                            set_editing_id.set(None);
                        }
                    />
                </td>
            </Show>
        </tr>
    }
}
