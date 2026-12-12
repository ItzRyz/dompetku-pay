use laravel::db::{self, Transaction, col};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("invoices", |table| {
            table.uuid("id").primary().default(db::raw!("gen_random_uuid()"));
            table.foreign_id("merchant_id").constrained().cascade_on_delete();
            table.string("external_id");
            table.big_integer("amount");
            table.string("status").default("pending");
            table.timestamp("expires_at");
            table
                .foreign_uuid("transaction_id")
                .nullable()
                .references("transactions");
            table.timestamps();
            table.index(["merchant_id", "external_id"]);
            table.check("invoices_amount_check", col("amount").ge(1));
        })
        .await
}
