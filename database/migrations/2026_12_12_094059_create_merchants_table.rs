use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("merchants", |table| {
            table.id();
            table.foreign_id("user_id").unique().constrained().cascade_on_delete();
            table.string("name");
            table.string("api_key_hash").unique();
            table.string("webhook_url").nullable();
            table.string("webhook_secret");
            table.timestamps();
        })
        .await
}
