use crate::account::AccountOption;
use crate::filters::{
    FilterView, FilteredTransactionsView, delete_filter, get_filter_accounts,
    get_filtered_transactions, get_filters, insert_filter, update_filter,
};
use crate::time_range::{TimeRange, TimeRangeSelector};
use leptos::prelude::*;
use leptos::task::spawn_local;
use leptos::wasm_bindgen::JsCast;

/// Page with an account selector (multiple selection) and one tab per selected account.
/// Each tab shows the editable list of filters of that account.
#[component]
pub fn FiltersPage() -> impl IntoView {
    // Loaded in the browser only (effects do not run during server side rendering): the server
    // has no database context while rendering a page, so a server side call would fail on a
    // full page load.
    let accounts = RwSignal::new(None::<Result<Vec<AccountOption>, ServerFnError>>);
    Effect::new(move |_| {
        spawn_local(async move {
            accounts.set(Some(get_filter_accounts().await));
        });
    });
    let (selected_ids, set_selected_ids) = signal::<Vec<i32>>(Vec::new());
    let (active_id, set_active_id) = signal::<Option<i32>>(None);
    let (selected_time_range, set_selected_time_range) = signal(TimeRange::All);
    // Incremented whenever a filter has been inserted, updated or deleted
    let (filters_version, set_filters_version) = signal(0u32);

    // Categorize the transactions of the selected accounts again whenever the selected
    // accounts, the filters or the time range change. Like the accounts, this is requested in
    // the browser only.
    let filtered = RwSignal::new(None::<Result<FilteredTransactionsView, ServerFnError>>);
    let latest_request = StoredValue::new(0u32);
    Effect::new(move |_| {
        let account_ids = selected_ids.get();
        let time_range = selected_time_range.get();
        filters_version.track();

        let request = latest_request.get_value() + 1;
        latest_request.set_value(request);
        if account_ids.is_empty() {
            filtered.set(None);
            return;
        }
        spawn_local(async move {
            let result = get_filtered_transactions(account_ids, time_range).await;
            // Ignore the response if a newer request has been started in the meantime
            if latest_request.try_get_value() == Some(request) {
                filtered.set(Some(result));
            }
        });
    });

    // The active tab, falling back to the first one if the active account has been deselected
    let current_tab = Memo::new(move |_| {
        let ids = selected_ids.get();
        match active_id.get() {
            Some(id) if ids.contains(&id) => Some(id),
            _ => ids.first().copied(),
        }
    });
    let is_active = move |id: i32| current_tab.get() == Some(id);
    let is_hidden = move |id: i32| current_tab.get() != Some(id);

    let account_name = move |id: i32| {
        accounts
            .get()
            .and_then(|result| result.ok())
            .and_then(|list| list.into_iter().find(|a| a.id == id))
            .map(|a| a.display_name())
            .unwrap_or_else(|| format!("Account {}", id))
    };

    let on_selection_changed = move |ev: leptos::ev::Event| {
        let select = event_target::<web_sys::HtmlSelectElement>(&ev);
        let options = select.selected_options();
        let mut ids = Vec::new();
        for i in 0..options.length() {
            if let Some(opt) = options.item(i)
                && let Ok(opt) = opt.dyn_into::<web_sys::HtmlOptionElement>()
                && let Ok(id) = opt.value().parse::<i32>()
            {
                ids.push(id);
            }
        }
        // Switch to the tab of a newly selected account
        let old_ids = selected_ids.get_untracked();
        if let Some(new_id) = ids.iter().find(|id| !old_ids.contains(id)) {
            set_active_id.set(Some(*new_id));
        }
        set_selected_ids.set(ids);
    };

    view! {
        <div class="filters-page">
            <div class="account-selector">
                <label for="account-select">"Select Accounts: "</label>
                {move || {
                    match accounts.get() {
                        None => view! { <p>"Loading accounts..."</p> }.into_any(),
                        Some(result) => match result {
                            Ok(list) => view! {
                                <select id="account-select" multiple on:change=on_selection_changed>
                                    <For
                                        each=move || list.clone()
                                        key=|account| account.id
                                        children=move |account: AccountOption| {
                                            view! {
                                                <option value=account.id>{account.display_name()}</option>
                                            }
                                        }
                                    />
                                </select>
                            }.into_any(),
                            Err(e) => view! {
                                <p class="error">{format!("Failed to load accounts: {}", e)}</p>
                            }.into_any(),
                        },
                    }
                }}
            </div>

            <Show when=move || selected_ids.get().is_empty()>
                <p>"Select one or more accounts to display their filters."</p>
            </Show>

            <div class="tabs" role="tablist">
                <For
                    each=move || selected_ids.get()
                    key=|id| *id
                    children=move |id| {
                        view! {
                            <button
                                class="tab"
                                role="tab"
                                class:active=move || is_active(id)
                                on:click=move |_| set_active_id.set(Some(id))
                            >
                                {move || account_name(id)}
                            </button>
                        }
                    }
                />
            </div>
            // All tabs stay in the DOM (only hidden), so unsaved edits survive a tab switch
            <For
                each=move || selected_ids.get()
                key=|id| *id
                children=move |id| {
                    view! {
                        <div class="tab-panel" role="tabpanel" class:hidden=move || is_hidden(id)>
                            <FiltersTab account_id=id set_filters_version=set_filters_version />
                        </div>
                    }
                }
            />
            <div class="time-range-wrapper">
                <TimeRangeSelector set_selected=set_selected_time_range />
            </div>
            {move || {
                filtered.get().map(|result| match result {
                    Ok(data) => {
                        let accounts = accounts.get().and_then(|r| r.ok()).unwrap_or_default();
                        view! { <FilteredTransactionsTables data=data accounts=accounts /> }.into_any()
                    }
                    Err(e) => view! {
                        <p class="error">{format!("Failed to categorize transactions: {}", e)}</p>
                    }.into_any(),
                })
            }}
        </div>
    }
}

/// The result of applying the filters to the cash transactions of the selected accounts:
/// one table with the total amount per category (filter) and currency, one with the
/// transactions that have not been categorized.
#[component]
fn FilteredTransactionsTables(
    data: FilteredTransactionsView,
    accounts: Vec<AccountOption>,
) -> impl IntoView {
    let account_name = move |id: i32| {
        accounts
            .iter()
            .find(|a| a.id == id)
            .map(|a| a.display_name())
            .unwrap_or_else(|| format!("Account {}", id))
    };
    let no_categories = data.categories.is_empty();
    let no_uncategorized = data.uncategorized.is_empty();

    view! {
        <div class="filtered-transactions">
            <h2>"Categories"</h2>
            <table class="table categories-table">
                <thead>
                    <tr>
                        <th class="header-cell">"Category"</th>
                        <th class="header-cell">"Currency"</th>
                        <th class="header-cell">"Amount"</th>
                    </tr>
                </thead>
                <tbody>
                    {data.categories.into_iter().map(|category| view! {
                        <tr>
                            <td class="cell">{category.name}</td>
                            <td class="cell">{category.currency}</td>
                            <td class="cell">{format!("{:.2}", category.amount)}</td>
                        </tr>
                    }).collect_view()}
                </tbody>
            </table>
            {no_categories.then(|| view! { <p>"No categorized transactions."</p> })}

            <h2>"Uncategorized Transactions"</h2>
            <table class="table transactions-table uncategorized-table">
                <thead>
                    <tr>
                        <th class="header-cell">"Account"</th>
                        <th class="header-cell">"Date"</th>
                        <th class="header-cell">"Amount"</th>
                        <th class="header-cell">"Currency"</th>
                        <th class="header-cell note">"Note"</th>
                    </tr>
                </thead>
                <tbody>
                    {data.uncategorized.into_iter().map(|t| view! {
                        <tr>
                            <td class="cell">{account_name(t.account_id)}</td>
                            <td class="cell">{t.date}</td>
                            <td class="cell">{format!("{:.2}", t.amount)}</td>
                            <td class="cell">{t.currency}</td>
                            <td class="cell note">{t.note}</td>
                        </tr>
                    }).collect_view()}
                </tbody>
            </table>
            {no_uncategorized.then(|| view! { <p>"No uncategorized transactions."</p> })}
        </div>
    }
}

#[component]
fn FiltersTab(account_id: i32, set_filters_version: WriteSignal<u32>) -> impl IntoView {
    let filters = Resource::new(
        move || account_id,
        |id| async move { get_filters(id).await },
    );

    view! {
        <Suspense fallback=|| view! { <p>"Loading filters..."</p> }>
            {move || {
                filters.get().map(|result| match result {
                    Ok(list) => view! {
                        <FiltersTable
                            account_id=account_id
                            filters=list
                            set_filters_version=set_filters_version
                        />
                    }.into_any(),
                    Err(e) => view! {
                        <p class="error">{format!("Failed to load filters: {}", e)}</p>
                    }.into_any(),
                })
            }}
        </Suspense>
    }
}

/// A row of the table. The key identifies the row locally, since the name of a new row
/// is not yet known (and not yet unique).
#[derive(Debug, Clone)]
struct FilterRow {
    key: u32,
    name: String,
    search_string: String,
    saved: bool,
}

#[component]
fn FiltersTable(
    account_id: i32,
    filters: Vec<FilterView>,
    set_filters_version: WriteSignal<u32>,
) -> impl IntoView {
    let initial_rows: Vec<FilterRow> = filters
        .into_iter()
        .enumerate()
        .map(|(i, f)| FilterRow {
            key: i as u32,
            name: f.name,
            search_string: f.search_string,
            saved: true,
        })
        .collect();
    let (next_key, set_next_key) = signal(initial_rows.len() as u32);
    let (table_data, set_table_data) = signal(initial_rows);
    let (editing_key, set_editing_key) = signal::<Option<u32>>(None);
    let (error_message, set_error_message) = signal::<Option<String>>(None);

    let add_new_row = move |_| {
        let key = next_key.get();
        set_table_data.update(|rows| {
            rows.push(FilterRow {
                key,
                name: String::new(),
                search_string: String::new(),
                saved: false,
            })
        });
        set_editing_key.set(Some(key));
        set_next_key.set(key + 1);
    };
    let is_empty = move || table_data.get().is_empty();

    view! {
        <div class="top-button">
            <img class="icon" width=25 src="plus.svg" title="Add filter" on:click=add_new_row />
        </div>
        {move || {
            error_message.get().map(|msg| view! {
                <p class="error">{msg}</p>
            })
        }}
        <table class="table">
            <thead>
                <tr>
                    <th class="header-cell">"Name"</th>
                    <th class="header-cell">"Search String"</th>
                    <th class="header-cell">"Actions"</th>
                </tr>
            </thead>
            <tbody>
                <For
                    each=move || table_data.get()
                    key=|row| row.key
                    children=move |row| {
                        view! {
                            <EditableFilterRow
                                row=row
                                account_id=account_id
                                editing_key=editing_key
                                set_editing_key=set_editing_key
                                set_table_data=set_table_data
                                set_error_message=set_error_message
                                set_filters_version=set_filters_version
                            />
                        }
                    }
                />
            </tbody>
        </table>
        <Show when=is_empty>
            <p>"No filters defined for this account."</p>
        </Show>
    }
}

#[component]
fn EditableFilterRow(
    row: FilterRow,
    account_id: i32,
    editing_key: ReadSignal<Option<u32>>,
    set_editing_key: WriteSignal<Option<u32>>,
    set_table_data: WriteSignal<Vec<FilterRow>>,
    set_error_message: WriteSignal<Option<String>>,
    set_filters_version: WriteSignal<u32>,
) -> impl IntoView {
    let key = row.key;
    let saved = RwSignal::new(row.saved);
    let (edit_name, set_edit_name) = signal(row.name.clone());
    let (edit_search, set_edit_search) = signal(row.search_string.clone());
    // The search string as stored in the database, restored when editing is cancelled
    let (saved_search, set_saved_search) = signal(row.search_string.clone());

    let is_editing = move || editing_key.get() == Some(key);
    let remove_row = move || {
        set_table_data.update(|rows| rows.retain(|r| r.key != key));
    };

    let save = move |_| {
        let name = edit_name.get().trim().to_string();
        if name.is_empty() {
            set_error_message.set(Some("The name of a filter must not be empty".to_string()));
            return;
        }
        let filter = FilterView {
            name: name.clone(),
            account_id,
            search_string: edit_search.get(),
        };
        let is_saved = saved.get();
        spawn_local(async move {
            let result = if is_saved {
                update_filter(filter.clone()).await
            } else {
                insert_filter(filter.clone()).await
            };
            match result {
                Ok(_) => {
                    log::info!("Filter saved successfully");
                    set_error_message.set(None);
                    set_edit_name.set(name);
                    set_saved_search.set(filter.search_string);
                    saved.set(true);
                    set_editing_key.set(None);
                    set_filters_version.update(|v| *v += 1);
                }
                // stay in edit mode, such that the input can be corrected
                Err(e) => {
                    log::error!("Failed to save filter: {}", e);
                    set_error_message.set(Some(format!("Failed to save filter: {}", e)));
                }
            }
        });
    };

    let cancel = move |_| {
        if saved.get() {
            set_edit_search.set(saved_search.get());
        } else {
            remove_row();
        }
        set_error_message.set(None);
        set_editing_key.set(None);
    };

    let delete = move |_| {
        if saved.get() {
            let name = edit_name.get();
            spawn_local(async move {
                match delete_filter(name, account_id).await {
                    Ok(_) => {
                        log::info!("Filter deleted successfully");
                        set_error_message.set(None);
                        // before the row (and the signals it owns) is removed
                        set_filters_version.update(|v| *v += 1);
                        remove_row();
                    }
                    Err(e) => {
                        log::error!("Failed to delete filter: {}", e);
                        set_error_message.set(Some(format!("Failed to delete filter: {}", e)));
                    }
                }
            });
        } else {
            remove_row();
        }
        set_editing_key.set(None);
    };

    view! {
        <tr>
            <Show
                when=is_editing
                fallback=move || {
                    view! {
                        <td class="cell">{edit_name}</td>
                        <td class="cell">{saved_search}</td>
                        <td class="button-cell">
                            <img
                                class="icon"
                                width=25
                                src="locked.svg"
                                title="Edit"
                                on:click=move |_| set_editing_key.set(Some(key))
                            />
                            <img
                                class="icon"
                                width=25
                                src="cross.svg"
                                title="Delete"
                                on:click=delete
                            />
                        </td>
                    }
                }
            >
                <td class="cell edit">
                    // The name is the key of the filter and can only be chosen for new filters
                    <Show when=move || !saved.get() fallback=move || view! { {edit_name} }>
                        <input
                            type="text"
                            class="input"
                            prop:value=edit_name
                            on:input=move |ev| set_edit_name.set(event_target_value(&ev))
                        />
                    </Show>
                </td>
                <td class="cell edit">
                    <input
                        type="text"
                        class="input"
                        prop:value=edit_search
                        on:input=move |ev| set_edit_search.set(event_target_value(&ev))
                    />
                </td>
                <td class="button-cell">
                    <img class="icon" width=25 src="check.svg" title="Save" on:click=save />
                    <img class="icon" width=25 src="unlocked.svg" title="Cancel" on:click=cancel />
                </td>
            </Show>
        </tr>
    }
}
