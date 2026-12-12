use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("settlements", |table| {
            table.id();
            table.foreign_id("group_id").constrained().cascade_on_delete();
            table.foreign_id("from_user").references("users");
            table.foreign_id("to_user").references("users");
            table.big_integer("amount");
            table.foreign_uuid("transaction_id").references("transactions");
            table.timestamps();
        })
        .await
}
