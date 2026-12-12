use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("groups", |table| {
            table.id();
            table.string("name");
            table.foreign_id("created_by").references("users").cascade_on_delete();
            table.timestamps();
        })
        .await
}
