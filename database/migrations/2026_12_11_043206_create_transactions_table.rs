use laravel::db::{self, Transaction, col};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("transactions", |table| {
            table.uuid("id").primary().default(db::raw!("gen_random_uuid()"));
            table.string("type");
            table.big_integer("amount");
            table.string("status").default("completed");
            table.text("description").nullable();
            table.string("idempotency_key").unique();
            table.timestamps();
            table.check("transactions_amount_check", col("amount").ge(1));
        })
        .await
}
