use laravel::OrAbort;
use laravel::db::{self, Transaction};

pub enum TxType {
    Transfer,
    Topup,
    Settlement,
    Payment,
}

impl TxType {
    fn as_str(&self) -> &'static str {
        match self {
            TxType::Transfer => "transfer",
            TxType::Topup => "topup",
            TxType::Settlement => "settlement",
            TxType::Payment => "payment",
        }
    }
}

pub async fn wallet_of(user_id: i64) -> laravel::Result<i64> {
    db::query!("SELECT id FROM wallets WHERE user_id = {user_id}")
        .scalar::<i64>()
        .await?
        .or_abort(404)
}

pub async fn transfer(
    from_wallet: i64,
    to_wallet: i64,
    amount: i64,
    tx_type: TxType,
    idempotency_key: &str,
    description: Option<&str>,
) -> laravel::Result<String> {
    db::transaction(async |tx| {
        transfer_in(
            tx,
            from_wallet,
            to_wallet,
            amount,
            tx_type,
            idempotency_key,
            description,
        )
        .await
    })
    .await
}

pub async fn transfer_in(
    tx: &mut Transaction<'_>,
    from_wallet: i64,
    to_wallet: i64,
    amount: i64,
    tx_type: TxType,
    idempotency_key: &str,
    description: Option<&str>,
) -> laravel::Result<String> {
    laravel::abort_if(amount <= 0 || from_wallet == to_wallet, 422)?;
    let kind = tx_type.as_str();

    if let Some(row) = db::query!(
        tx,
        "SELECT id::text AS id FROM transactions WHERE idempotency_key = {idempotency_key}"
    )
    .select_one()
    .await?
    {
        return row.try_get::<String>("id");
    }

    let (a, b) = (from_wallet.min(to_wallet), from_wallet.max(to_wallet));
    db::query!(
        tx,
        "SELECT id FROM wallets WHERE id IN ({a}, {b}) ORDER BY id FOR UPDATE"
    )
    .select()
    .await?;

    let from_after: i64 = db::query!(
        tx,
        "UPDATE wallets SET balance = balance - {amount}, updated_at = now()
         WHERE id = {from_wallet} AND balance >= {amount} RETURNING balance"
    )
    .scalar::<i64>()
    .await?
    .or_abort(422)?;

    let to_after: i64 = db::query!(
        tx,
        "UPDATE wallets SET balance = balance + {amount}, updated_at = now()
         WHERE id = {to_wallet} RETURNING balance"
    )
    .scalar::<i64>()
    .await?
    .or_abort(404)?;

    let tx_id: String = db::query!(
        tx,
        "INSERT INTO transactions (type, amount, description, idempotency_key, created_at, updated_at)
         VALUES ({kind}, {amount}, {description}, {idempotency_key}, now(), now())
         RETURNING id::text"
    )
    .scalar::<String>()
    .await?
    .or_abort(500)?;

    db::query!(tx,
        "INSERT INTO ledger_entries (transaction_id, wallet_id, direction, amount, balance_after, created_at, updated_at) VALUES
         ({tx_id}::uuid, {from_wallet}, 'debit',  {amount}, {from_after}, now(), now()),
         ({tx_id}::uuid, {to_wallet},   'credit', {amount}, {to_after},   now(), now())")
        .insert().await?;

    Ok(tx_id)
}
