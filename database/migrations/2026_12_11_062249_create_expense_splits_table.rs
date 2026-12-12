use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("expense_splits", |table| {
            table.id();
            table.foreign_id("expense_id").constrained().cascade_on_delete();
            table.foreign_id("user_id").constrained();
            table.big_integer("share_amount");
            table.timestamps();
        })
        .await
}
