use laravel::auth::Authenticated;
use laravel::db;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;

use crate::models::User;
use crate::services::{ledger, split};

async fn ensure_member(group_id: i64, user_id: i64) -> laravel::Result<()> {
    db::query!("SELECT 1 FROM group_members WHERE group_id = {group_id} AND user_id = {user_id}")
        .select_one()
        .await?
        .or_abort(403)?;
    Ok(())
}

#[laravel::input]
#[validate(anyone)]
pub struct NewGroup {
    #[validate(required, max_length(100))]
    name: String,
}

pub async fn store(user: Authenticated<User>, Valid(form): Valid<NewGroup>) -> laravel::Result<Redirect> {
    let (uid, name) = (user.id, form.name);
    let group_id = db::transaction(async |tx| {
        let gid = db::query!(
            tx,
            "INSERT INTO groups (name, created_by, created_at, updated_at)
                                  VALUES ({name}, {uid}, now(), now()) RETURNING id"
        )
        .insert_returning_id()
        .await?
        .expect("group id");
        db::query!(
            tx,
            "INSERT INTO group_members (group_id, user_id, created_at, updated_at)
                        VALUES ({gid}, {uid}, now(), now())"
        )
        .insert()
        .await?;
        Ok(gid)
    })
    .await?;
    Ok(redirect!(show, group_id))
}

#[laravel::input]
#[validate(anyone)]
pub struct AddMember {
    #[transform(lowercase)]
    #[validate(required, email)]
    email: String,
}

pub async fn add_member(
    user: Authenticated<User>,
    Params(group_id): Params<i64>,
    Valid(form): Valid<AddMember>,
) -> laravel::Result<Redirect> {
    ensure_member(group_id, user.id as i64).await?;
    let email = form.email;
    let new_uid = db::query!("SELECT id FROM users WHERE email = {email}")
        .scalar::<i64>()
        .await?
        .or_abort(404)?;
    let exists = db::query!("SELECT 1 FROM group_members WHERE group_id = {group_id} AND user_id = {new_uid}")
        .select_one()
        .await?;
    if exists.is_none() {
        db::query!(
            "INSERT INTO group_members (group_id, user_id, created_at, updated_at)
                    VALUES ({group_id}, {new_uid}, now(), now())"
        )
        .insert()
        .await?;
    }
    Ok(redirect!(show, group_id))
}

#[laravel::input]
#[validate(anyone)]
pub struct NewExpense {
    #[validate(required, max_length(100))]
    title: String,
    #[validate(required)]
    amount: i64,
    #[validate(required)]
    member_ids: Vec<i64>,
}

pub async fn add_expense(
    user: Authenticated<User>,
    Params(group_id): Params<i64>,
    Valid(form): Valid<NewExpense>,
) -> laravel::Result<Redirect> {
    ensure_member(group_id, user.id as i64).await?;
    if form.amount <= 0 || form.member_ids.is_empty() {
        return Err(laravel::abort(422));
    }
    for &m in &form.member_ids {
        ensure_member(group_id, m).await?;
    }

    let shares = split::equal_shares(form.amount, &form.member_ids);
    let (uid, title, amount) = (user.id, form.title, form.amount);

    db::transaction(async |tx| {
        let eid = db::query!(
            tx,
            "INSERT INTO expenses (group_id, paid_by, title, amount, created_at, updated_at)
                                  VALUES ({group_id}, {uid}, {title}, {amount}, now(), now()) RETURNING id"
        )
        .insert_returning_id()
        .await?
        .expect("expense id");
        for (member, share) in &shares {
            db::query!(
                tx,
                "INSERT INTO expense_splits (expense_id, user_id, share_amount, created_at, updated_at)
                            VALUES ({eid}, {member}, {share}, now(), now())"
            )
            .insert()
            .await?;
        }
        Ok(())
    })
    .await?;
    Ok(redirect!(show, group_id))
}

async fn suggestions(group_id: i64) -> laravel::Result<Vec<(i64, i64, i64)>> {
    let rows = |sql_rows: Vec<_>| -> laravel::Result<Vec<(i64, i64)>> { Ok(sql_rows) };
    let _ = rows; // (placeholder agar fokus ke query di bawah)

    let paid = db::query!(
        "SELECT paid_by AS u, SUM(amount)::bigint AS a FROM expenses
                           WHERE group_id = {group_id} GROUP BY paid_by"
    )
    .select()
    .await?
    .iter()
    .map(|r| Ok((r.try_get::<i64>("u")?, r.try_get::<i64>("a")?)))
    .collect::<laravel::Result<Vec<_>>>()?;
    let owed = db::query!(
        "SELECT s.user_id AS u, SUM(s.share_amount)::bigint AS a FROM expense_splits s
                           JOIN expenses e ON e.id = s.expense_id
                           WHERE e.group_id = {group_id} GROUP BY s.user_id"
    )
    .select()
    .await?
    .iter()
    .map(|r| Ok((r.try_get::<i64>("u")?, r.try_get::<i64>("a")?)))
    .collect::<laravel::Result<Vec<_>>>()?;
    let settled = db::query!("SELECT from_user, to_user, amount FROM settlements WHERE group_id = {group_id}")
        .select()
        .await?
        .iter()
        .map(|r| {
            Ok((
                r.try_get::<i64>("from_user")?,
                r.try_get::<i64>("to_user")?,
                r.try_get::<i64>("amount")?,
            ))
        })
        .collect::<laravel::Result<Vec<_>>>()?;

    Ok(split::simplify(&split::net_balances(&paid, &owed, &settled)))
}

pub async fn show(user: Authenticated<User>, Params(group_id): Params<i64>) -> laravel::Result<Page> {
    ensure_member(group_id, user.id as i64).await?;
    let debts: Vec<_> = suggestions(group_id)
        .await?
        .into_iter()
        .map(|(f, t, a)| serde_json::json!({ "from": f, "to": t, "amount": a }))
        .collect();
    Ok(inertia::render(
        "Groups/Show",
        props! { "group_id" => group_id, "debts" => debts },
    ))
}

#[laravel::input]
#[validate(anyone)]
pub struct Settle {
    #[validate(required)]
    to_user: i64,
    #[validate(required)]
    idempotency_key: String,
}

pub async fn settle(
    user: Authenticated<User>,
    Params(group_id): Params<i64>,
    Valid(form): Valid<Settle>,
) -> laravel::Result<Redirect> {
    ensure_member(group_id, user.id as i64).await?;
    let (me, to) = (user.id as i64, form.to_user);
    let (from_w, to_w) = (ledger::wallet_of(me).await?, ledger::wallet_of(to).await?);
    let key = form.idempotency_key;

    let amount = suggestions(group_id)
        .await?
        .into_iter()
        .find(|&(f, t, _)| f == me && t == to)
        .map(|(_, _, a)| a)
        .or_abort(422)?;

    db::transaction(async |tx| {
        let tx_id = ledger::transfer_in(
            tx,
            from_w,
            to_w,
            amount,
            ledger::TxType::Settlement,
            &key,
            Some("Pelunasan split bill"),
        )
        .await?;

        db::query!(
            tx,
            "INSERT INTO settlements (group_id, from_user, to_user, amount, transaction_id, created_at, updated_at)
                        VALUES ({group_id}, {me}, {to}, {amount}, {tx_id}::uuid, now(), now())"
        )
        .insert()
        .await?;

        Ok(())
    })
    .await?;

    Ok(redirect!(show, group_id))
}
