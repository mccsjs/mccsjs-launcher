use rusqlite::{params, OptionalExtension};

use crate::{
    auth::account::{offline_token, Account, AccountType, AccountView},
    credentials::{
        account_access_token, microsoft_access_token, microsoft_refresh_token,
        yggdrasil_client_token, CredentialStore,
    },
    error::{Error, Result},
};

use super::Db;

impl Db {
    pub fn load_active_account(&self, credentials: &CredentialStore) -> Result<Option<Account>> {
        let account = {
            let conn = self.0.lock().unwrap();
            conn.query_row(
                "SELECT id, name, expires_at, account_type, api_root
                 FROM accounts WHERE is_active = 1 LIMIT 1",
                [],
                |row| {
                    let type_text: String = row.get(3)?;
                    Ok(Account {
                        id: row.get(0)?,
                        name: row.get(1)?,
                        account_type: parse_account_type(&type_text),
                        mc_access_token: String::new(),
                        refresh_token: String::new(),
                        expires_at: row.get(2)?,
                        api_root: row.get(4)?,
                    })
                },
            )
            .optional()?
        };
        account
            .map(|account| hydrate_account(credentials, account))
            .transpose()
    }

    pub fn load_account_by_id(
        &self,
        credentials: &CredentialStore,
        id: &str,
    ) -> Result<Option<Account>> {
        let account = {
            let conn = self.0.lock().unwrap();
            conn.query_row(
                "SELECT id, name, expires_at, account_type, api_root
                 FROM accounts WHERE id = ?1",
                [id],
                |row| {
                    let type_text: String = row.get(3)?;
                    Ok(Account {
                        id: row.get(0)?,
                        name: row.get(1)?,
                        account_type: parse_account_type(&type_text),
                        mc_access_token: String::new(),
                        refresh_token: String::new(),
                        expires_at: row.get(2)?,
                        api_root: row.get(4)?,
                    })
                },
            )
            .optional()?
        };
        account
            .map(|account| hydrate_account(credentials, account))
            .transpose()
    }

    pub fn save_account(
        &self,
        credentials: &CredentialStore,
        account: &Account,
        make_active: bool,
    ) -> Result<()> {
        match account.account_type {
            AccountType::Microsoft => {
                credentials.set(
                    &microsoft_access_token(&account.id),
                    &account.mc_access_token,
                )?;
                credentials.set(
                    &microsoft_refresh_token(&account.id),
                    &account.refresh_token,
                )?;
            }
            AccountType::Offline => {
                credentials.set(&account_access_token(&account.id), &account.mc_access_token)?;
            }
            AccountType::Yggdrasil => {
                credentials.set(&account_access_token(&account.id), &account.mc_access_token)?;
                credentials.set(&yggdrasil_client_token(&account.id), &account.refresh_token)?;
            }
        }

        let mut guard = self.0.lock().unwrap();
        let tx = guard.transaction()?;
        if make_active {
            tx.execute("UPDATE accounts SET is_active = 0", [])?;
        }
        tx.execute(
            "INSERT INTO accounts(id, name, expires_at, is_active, account_type, api_root)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(id) DO UPDATE SET
                name = excluded.name,
                expires_at = excluded.expires_at,
                account_type = excluded.account_type,
                api_root = excluded.api_root,
                is_active = CASE WHEN excluded.is_active THEN 1 ELSE accounts.is_active END",
            params![
                account.id,
                account.name,
                account.expires_at,
                make_active,
                account.account_type.as_str(),
                account.api_root,
            ],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn set_active_account_id(&self, account_id: &str) -> Result<bool> {
        let mut guard = self.0.lock().unwrap();
        let tx = guard.transaction()?;
        let exists: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM accounts WHERE id = ?1)",
            params![account_id],
            |row| row.get(0),
        )?;
        if !exists {
            return Ok(false);
        }
        tx.execute(
            "UPDATE accounts SET is_active = (id = ?1)",
            params![account_id],
        )?;
        tx.commit()?;
        Ok(true)
    }

    pub fn remove_account_metadata(&self, account_id: &str) -> Result<usize> {
        let mut guard = self.0.lock().unwrap();
        let tx = guard.transaction()?;
        let was_active: Option<bool> = tx
            .query_row(
                "SELECT is_active FROM accounts WHERE id = ?1",
                params![account_id],
                |row| row.get(0),
            )
            .optional()?;
        tx.execute("DELETE FROM accounts WHERE id = ?1", params![account_id])?;
        if was_active == Some(true) {
            tx.execute(
                "UPDATE accounts SET is_active = 1
                 WHERE rowid = (SELECT min(rowid) FROM accounts)",
                [],
            )?;
        }
        let remaining = tx.query_row("SELECT count(*) FROM accounts", [], |row| {
            row.get::<_, i64>(0)
        })? as usize;
        tx.commit()?;
        Ok(remaining)
    }

    pub fn list_account_views(&self) -> Result<Vec<AccountView>> {
        let conn = self.0.lock().unwrap();
        let mut stmt =
            conn.prepare("SELECT id, name, is_active, account_type FROM accounts ORDER BY rowid")?;
        let rows = stmt.query_map([], |row| {
            let type_text: String = row.get(3)?;
            Ok(AccountView {
                id: row.get(0)?,
                name: row.get(1)?,
                active: row.get(2)?,
                account_type: parse_account_type(&type_text),
            })
        })?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(Into::into)
    }

    pub fn delete_account_credentials(
        &self,
        credentials: &CredentialStore,
        account_id: &str,
    ) -> Result<()> {
        for key in [
            microsoft_access_token(account_id),
            microsoft_refresh_token(account_id),
            account_access_token(account_id),
            yggdrasil_client_token(account_id),
        ] {
            credentials.delete(&key)?;
        }
        Ok(())
    }
}

fn parse_account_type(text: &str) -> AccountType {
    match text {
        "offline" => AccountType::Offline,
        "yggdrasil" => AccountType::Yggdrasil,
        _ => AccountType::Microsoft,
    }
}

fn hydrate_account(credentials: &CredentialStore, account: Account) -> Result<Account> {
    match account.account_type {
        AccountType::Microsoft => {
            let access_key = microsoft_access_token(&account.id);
            let refresh_key = microsoft_refresh_token(&account.id);
            Ok(Account {
                mc_access_token: credentials.get(&access_key)?.ok_or_else(missing_sign_in)?,
                refresh_token: credentials.get(&refresh_key)?.ok_or_else(missing_sign_in)?,
                ..account
            })
        }
        AccountType::Offline => {
            let access_key = account_access_token(&account.id);
            Ok(Account {
                mc_access_token: credentials
                    .get(&access_key)?
                    .unwrap_or_else(|| offline_token(&account.name)),
                ..account
            })
        }
        AccountType::Yggdrasil => {
            let access_key = account_access_token(&account.id);
            let client_key = yggdrasil_client_token(&account.id);
            Ok(Account {
                mc_access_token: credentials.get(&access_key)?.ok_or_else(missing_sign_in)?,
                refresh_token: credentials.get(&client_key)?.ok_or_else(missing_sign_in)?,
                ..account
            })
        }
    }
}

fn missing_sign_in() -> Error {
    Error::other("此账户保存的登录信息已丢失。请移除账户后重新登录。")
}

#[cfg(test)]
mod tests {
    use crate::{auth::account::Account, credentials::tests::memory_store, db::Db};

    fn account() -> Account {
        Account {
            id: "account-id".to_string(),
            name: "Player".to_string(),
            account_type: crate::auth::account::AccountType::Microsoft,
            mc_access_token: "access-secret".to_string(),
            refresh_token: "refresh-secret".to_string(),
            expires_at: 42,
            api_root: None,
        }
    }

    #[test]
    fn account_tokens_are_kept_out_of_sqlite() {
        let db = Db::open_in_memory().unwrap();
        let credentials = memory_store();
        db.save_account(&credentials, &account(), true).unwrap();

        let secret_columns: usize =
            db.0.lock()
                .unwrap()
                .query_row(
                    "SELECT count(*) FROM pragma_table_info('accounts')
                 WHERE name IN ('mc_access_token', 'refresh_token')",
                    [],
                    |row| row.get::<_, i64>(0),
                )
                .unwrap() as usize;
        assert_eq!(secret_columns, 0);
        let loaded = db.load_active_account(&credentials).unwrap().unwrap();
        assert_eq!(loaded.refresh_token, "refresh-secret");
    }
}
