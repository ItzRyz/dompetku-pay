use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("users", |table| {
            table.integer("pin_attempts").default(0);
            table.timestamp("pin_locked_until").nullable();
        })
        .await
}
