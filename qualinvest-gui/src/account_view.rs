use crate::account::{
    AccountView, delete_account, get_user_accounts, insert_account, update_account,
};
use leptos::prelude::*;
use leptos::task::spawn_local;

#[component]
pub fn AccountsTable() -> impl IntoView {
    view! {
        <Suspense fallback=|| view! { <p>"Loading accounts..."</p> }>
            <Await future=get_user_accounts() let:accounts>
                {match accounts {
                    Ok((admin, accounts)) => view! {
                        <EditableAccountsTable admin=*admin accounts=accounts.clone() />
                    }.into_any(),
                    Err(e) => view! {
                        <p class="error">{format!("Failed to load accounts: {}", e)}</p>
                    }.into_any(),
                }}
            </Await>
        </Suspense>
    }
}

#[component]
fn EditableAccountsTable(admin: bool, accounts: Vec<AccountView>) -> impl IntoView {
    let (table_data, set_table_data) = signal(accounts);
    let (editing_id, set_editing_id) = signal::<Option<i32>>(None);
    let (next_id, set_next_id) = signal(-1);
    // Errors of reload, insert, update and delete calls; load errors are handled by AccountsTable
    let (error_message, set_error_message) = signal::<Option<String>>(None);
    let is_admin = move || admin;

    // Reload the account list after insert, update or delete (client side only)
    let reload_accounts = move || {
        spawn_local(async move {
            match get_user_accounts().await {
                Ok((_, accounts)) => {
                    set_error_message.set(None);
                    set_table_data.set(accounts);
                }
                Err(e) => {
                    log::error!("Failed to reload accounts: {}", e);
                    set_error_message.set(Some(format!("Failed to load accounts: {}", e)));
                }
            }
        })
    };

    let (pending_new_rows, set_pending_new_rows) = signal::<Vec<AccountView>>(Vec::new());

    let add_new_row = move |_| {
        let new_id = next_id.get();
        let new_row = AccountView {
            id: new_id,
            broker: String::new(),
            account_name: String::new(),
            user_name: None,
        };

        set_pending_new_rows.update(|rows| rows.push(new_row));
        set_editing_id.set(Some(new_id));
        set_next_id.set(new_id - 1);
    };

    let combined_data = move || {
        let mut data = table_data.get();
        data.extend(pending_new_rows.get());
        data
    };

    view! {
        <div class="top-button">
            <img class="icon" width=25 src="plus.svg" on:click=add_new_row />
        </div>
        {move || {
            error_message.get().map(|msg| view! {
                <p class="error">{msg}</p>
            })
        }}
        <table class="table">
            <thead>
                <tr>
                    <th class="header-cell">"Broker"</th>
                    <th class="header-cell">"Account Name"</th>
                    {move || is_admin().then(|| view! {
                        <th class="header-cell">"User"</th>
                    })}
                    <th class="header-cell">"Actions"</th>
                </tr>
            </thead>
            <tbody>
                <For
                    each=combined_data
                    key=|row| row.id
                    children=move |row| {
                        view! {
                            <EditableAccountRow
                                row=row
                                is_admin=is_admin
                                editing_id=editing_id
                                set_editing_id=set_editing_id
                                reload_accounts=reload_accounts
                                set_pending_new_rows=set_pending_new_rows
                                set_error_message=set_error_message
                            />
                        }
                    }
                />
            </tbody>
        </table>
    }
}

#[component]
fn EditableAccountRow(
    row: AccountView,
    is_admin: impl Fn() -> bool + Copy + Send + Sync + 'static,
    editing_id: ReadSignal<Option<i32>>,
    set_editing_id: WriteSignal<Option<i32>>,
    reload_accounts: impl Fn() + Copy + Send + Sync + 'static,
    set_pending_new_rows: WriteSignal<Vec<AccountView>>,
    set_error_message: WriteSignal<Option<String>>,
) -> impl IntoView {
    let row_id = row.id;
    let (edit_broker, set_edit_broker) = signal(row.broker.clone());
    let (edit_account_name, set_edit_account_name) = signal(row.account_name.clone());
    let (edit_user_name, set_edit_user_name) = signal(row.user_name.clone().unwrap_or_default());

    let is_editing = move || editing_id.get() == Some(row_id);

    view! {
        <tr>
            <Show
                when=is_editing
                fallback=move || {
                    view! {
                        <td class="cell">{edit_broker}</td>
                        <td class="cell">{edit_account_name}</td>
                        {move || is_admin().then(|| view! {
                            <td class="cell">{edit_user_name}</td>
                        })}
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
                                    if row_id > 0 {
                                        spawn_local(async move {
                                            match delete_account(row_id).await {
                                                Ok(_) => {
                                                    log::info!("Account deleted successfully");
                                                    set_error_message.set(None);
                                                    reload_accounts();
                                                }
                                                Err(e) => {
                                                    log::error!("Failed to delete account: {}", e);
                                                    set_error_message.set(Some(format!("Failed to delete account: {}", e)));
                                                }
                                            }
                                        });
                                    } else {
                                        set_pending_new_rows.update(|rows| {
                                            rows.retain(|r| r.id != row_id);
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
                        type="text"
                        class="input"
                        prop:value=edit_broker
                        on:input=move |ev| set_edit_broker.set(event_target_value(&ev))
                    />
                </td>
                <td class="cell edit">
                    <input
                        type="text"
                        class="input"
                        prop:value=edit_account_name
                        on:input=move |ev| set_edit_account_name.set(event_target_value(&ev))
                    />
                </td>
                {move || is_admin().then(|| view! {
                    <td class="cell edit">
                        <input
                            type="text"
                            class="input"
                            prop:value=edit_user_name
                            on:input=move |ev| set_edit_user_name.set(event_target_value(&ev))
                        />
                    </td>
                })}
                <td class="button-cell">
                    <img
                        class="icon"
                        width=25
                        src="check.svg"
                        on:click=move |_| {
                            let user_name = if is_admin() {
                                let name = edit_user_name.get();
                                if name.is_empty() { None } else { Some(name) }
                            } else {
                                None
                            };

                            let updated_row = AccountView {
                                id: row_id,
                                broker: edit_broker.get(),
                                account_name: edit_account_name.get(),
                                user_name,
                            };

                            if row_id > 0 {
                                let account_to_update = updated_row.clone();
                                spawn_local(async move {
                                    match update_account(account_to_update).await {
                                        Ok(_) => {
                                            log::info!("Account updated successfully");
                                            set_error_message.set(None);
                                            reload_accounts();
                                        }
                                        Err(e) => {
                                            log::error!("Failed to update account: {}", e);
                                            set_error_message.set(Some(format!("Failed to update account: {}", e)));
                                        }
                                    }
                                });
                            } else {
                                let account_to_insert = updated_row.clone();
                                spawn_local(async move {
                                    match insert_account(account_to_insert).await {
                                        Ok(new_id) => {
                                            log::info!("Account inserted successfully with id {}", new_id);
                                            set_error_message.set(None);
                                            set_pending_new_rows.update(|rows| {
                                                rows.retain(|r| r.id != row_id);
                                            });
                                            reload_accounts();
                                        }
                                        Err(e) => {
                                            log::error!("Failed to insert account: {}", e);
                                            set_error_message.set(Some(format!("Failed to insert account: {}", e)));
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
