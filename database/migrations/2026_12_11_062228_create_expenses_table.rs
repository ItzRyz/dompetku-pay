use laravel::db::{Transaction, col};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("expenses", |table| {
            table.id();
            table.foreign_id("group_id").constrained().cascade_on_delete();
            table.foreign_id("paid_by").references("users");
            table.string("title");
            table.big_integer("amount");
            table.timestamps();
            table.check("expenses_amount_check", col("amount").ge(1));
        })
        .await
}
