use std::collections::HashMap;

pub fn equal_shares(amount: i64, members: &[i64]) -> Vec<(i64, i64)> {
    let n = members.len() as i64;
    let base = amount / n;
    let mut rest = amount % n;
    members
        .iter()
        .map(|&m| {
            let extra = if rest > 0 {
                rest -= 1;
                1
            } else {
                0
            };
            (m, base + extra)
        })
        .collect()
}

pub fn net_balances(paid: &[(i64, i64)], owed: &[(i64, i64)], settled: &[(i64, i64, i64)]) -> HashMap<i64, i64> {
    let mut net = HashMap::new();
    for &(u, a) in paid {
        *net.entry(u).or_insert(0) += a;
    }
    for &(u, a) in owed {
        *net.entry(u).or_insert(0) -= a;
    }
    for &(f, t, a) in settled {
        *net.entry(f).or_insert(0) += a;
        *net.entry(t).or_insert(0) -= a;
    }
    net
}

pub fn simplify(net: &HashMap<i64, i64>) -> Vec<(i64, i64, i64)> {
    let mut debtors: Vec<(i64, i64)> = net.iter().filter(|&(_, &v)| v < 0).map(|(&u, &v)| (u, -v)).collect();
    let mut creditors: Vec<(i64, i64)> = net.iter().filter(|&(_, &v)| v > 0).map(|(&u, &v)| (u, v)).collect();
    debtors.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    creditors.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));

    let (mut i, mut j, mut out) = (0, 0, Vec::new());
    while i < debtors.len() && j < creditors.len() {
        let pay = debtors[i].1.min(creditors[j].1);
        out.push((debtors[i].0, creditors[j].0, pay));
        debtors[i].1 -= pay;
        creditors[j].1 -= pay;
        if debtors[i].1 == 0 {
            i += 1;
        }
        if creditors[j].1 == 0 {
            j += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bagi_rata_dengan_sisa() {
        assert_eq!(equal_shares(100, &[1, 2, 3]), vec![(1, 34), (2, 33), (3, 33)]);
    }

    #[test]
    fn tiga_orang_satu_bayar() {
        let net = net_balances(&[(1, 90_000)], &equal_shares(90_000, &[1, 2, 3]), &[]);
        let mut s = simplify(&net);
        s.sort();
        assert_eq!(s, vec![(2, 1, 30_000), (3, 1, 30_000)]);
    }

    #[test]
    fn sudah_lunas_tidak_ada_utang() {
        let net = net_balances(&[(1, 60_000)], &equal_shares(60_000, &[1, 2]), &[(2, 1, 30_000)]);
        assert!(simplify(&net).is_empty());
    }
}
