//! `peabiru allocate`: a budget of facilities shared among groups, from
//! the curve of each (what its first, second, third facility adds).

use crate::app::{AllocateArgs, AllocateTable};
use crate::common::*;
use peabiru_core::{allocate_budget_with, BudgetCriterion, BudgetGroup, BudgetRules};
use std::collections::HashMap;

/// A number that must be there: row `r`, column `c` of `csv`.
fn required(csv: &Csv, r: usize, c: usize) -> Res<f64> {
    match csv.num(r, c)? {
        Some(x) if !x.is_nan() => Ok(x),
        _ => Err(runtime(format!(
            "{}:{}: {} is missing",
            csv.path.display(),
            r + 2,
            csv.header[c]
        ))),
    }
}

/// A column of the groups named in an option, checked value by value.
fn rule<T>(
    csv: Option<&Csv>,
    option: &str,
    column: Option<&str>,
    read: impl Fn(&Csv, usize, usize) -> Res<T>,
) -> Res<Option<Vec<T>>> {
    let Some(column) = column else {
        return Ok(None);
    };
    let Some(csv) = csv else {
        return Err(usage(format!(
            "--{option} names a column of --groups, which was not given"
        )));
    };
    let c = csv.col(column)?;
    (0..csv.rows.len())
        .map(|r| read(csv, r, c))
        .collect::<Res<Vec<T>>>()
        .map(Some)
}

/// The error of a value of a column of the groups.
fn bad(csv: &Csv, r: usize, c: usize, must: &str) -> Fail {
    runtime(format!(
        "{}:{}: {} must be {must}, got '{}'",
        csv.path.display(),
        r + 2,
        csv.header[c],
        csv.get(r, c).trim()
    ))
}

pub fn allocate(a: AllocateArgs) -> Res<()> {
    let ctx = Ctx::new("allocate", a.quiet);
    let budget = count("budget", &a.budget, 1)? as usize;
    let criterion = BudgetCriterion::from_name(a.criterion.trim()).ok_or_else(|| {
        usage(format!(
            "--criterion must be utilitarian or maximin, got '{}'",
            a.criterion
        ))
    })?;
    if a.groups.is_none() && criterion == BudgetCriterion::Maximin {
        return Err(usage(
            "--groups is required with --criterion maximin (the demand of each group, for its \
             share covered)",
        ));
    }
    let table = a.groups.as_deref().map(Csv::read).transpose()?;
    let table = table.as_ref();
    let weights = rule(
        table,
        "weights",
        a.weights.as_deref(),
        |csv, r, c| match csv.num(r, c)? {
            Some(x) if x.is_finite() && x > 0.0 => Ok(x),
            _ => Err(bad(csv, r, c, "finite and greater than 0")),
        },
    )?;
    let tiers = rule(table, "tiers", a.tiers.as_deref(), |csv, r, c| {
        match csv.num(r, c)? {
            Some(x) if x >= 0.0 && x.fract() == 0.0 && x <= f64::from(i32::MAX) => Ok(x as u32),
            _ => Err(bad(csv, r, c, "a whole number from 0")),
        }
    })?;
    let eligible = rule(
        table,
        "eligible",
        a.eligible.as_deref(),
        |csv, r, c| match csv.get(r, c).trim().to_ascii_lowercase().as_str() {
            "true" => Ok(true),
            "false" => Ok(false),
            _ => Err(bad(csv, r, c, "true or false")),
        },
    )?;

    // the groups: those of --groups, or those of the curves as they come
    let known = table.is_some();
    let (mut ids, mut covered, mut total) = (Vec::new(), Vec::new(), Vec::new());
    let mut index: HashMap<String, usize> = HashMap::new();
    if let Some(csv) = table {
        let (cg, ct) = (csv.col("group")?, csv.col("total")?);
        let cc = csv.header.iter().position(|h| h == "covered");
        for r in 0..csv.rows.len() {
            let id = csv.get(r, cg).to_string();
            if index.insert(id.clone(), r).is_some() {
                return Err(runtime(format!(
                    "{}: the groups must not be duplicated (\"{id}\")",
                    csv.path.display()
                )));
            }
            ids.push(id);
            for (what, c, list) in [
                ("total", Some(ct), &mut total),
                ("covered", cc, &mut covered),
            ] {
                let x = c.map_or(Ok(0.0), |c| required(csv, r, c))?;
                if !(x.is_finite() && x >= 0.0) {
                    return Err(runtime(format!(
                        "{}:{}: {what} must be finite and not negative, got {}",
                        csv.path.display(),
                        r + 2,
                        num(x)
                    )));
                }
                list.push(x);
            }
        }
    }
    let curves = Csv::read(&a.curves)?;
    let (cg, cm) = (curves.col("group")?, curves.col("marginal")?);
    let co = curves.header.iter().position(|h| h == "order");
    // per group, its facilities: their place in the curve and what each adds
    let mut gains: Vec<Vec<(f64, f64)>> = vec![Vec::new(); ids.len()];
    let mut absent: Vec<String> = Vec::new();
    for r in 0..curves.rows.len() {
        let id = curves.get(r, cg);
        if id.is_empty() {
            return Err(runtime(format!(
                "{}:{}: group is missing",
                curves.path.display(),
                r + 2
            )));
        }
        let gain = required(&curves, r, cm)?;
        if !(gain.is_finite() && gain >= 0.0) {
            return Err(runtime(format!(
                "{}:{}: marginal must be finite and not negative, got {}",
                curves.path.display(),
                r + 2,
                num(gain)
            )));
        }
        let place = co.map_or(Ok(r as f64), |c| required(&curves, r, c))?;
        let g = match index.get(id) {
            Some(&g) => g,
            None if known => {
                if !absent.iter().any(|x| x == id) {
                    absent.push(id.to_string());
                }
                continue;
            }
            None => {
                index.insert(id.to_string(), ids.len());
                ids.push(id.to_string());
                covered.push(0.0);
                total.push(f64::NAN);
                gains.push(Vec::new());
                ids.len() - 1
            }
        };
        gains[g].push((place, gain));
    }
    if let (Some(csv), false) = (table, absent.is_empty()) {
        return Err(runtime(format!(
            "{} has groups that {} does not: {}",
            curves.path.display(),
            csv.path.display(),
            absent
                .iter()
                .take(10)
                .map(|g| format!("\"{g}\""))
                .collect::<Vec<_>>()
                .join(", ")
        )));
    }
    let mut marginal: Vec<Vec<f64>> = Vec::with_capacity(ids.len());
    for (g, list) in gains.iter_mut().enumerate() {
        // a stable sort: facilities with the same order stay as listed
        list.sort_by(|x, y| x.0.total_cmp(&y.0));
        let m: Vec<f64> = list.iter().map(|x| x.1).collect();
        if let Some(k) = (1..m.len()).find(|&k| m[k] - m[k - 1] > 1e-9 * m[k - 1].abs()) {
            return Err(runtime(format!(
                "{}: the gains of a group may not increase: in group \"{}\" a facility adds {} \
                 after one that adds {} (the curves of max_cover solved without swaps do not \
                 increase)",
                curves.path.display(),
                ids[g],
                num(m[k]),
                num(m[k - 1])
            )));
        }
        marginal.push(m);
    }
    let groups: Vec<BudgetGroup> = (0..ids.len())
        .map(|g| BudgetGroup {
            marginal: &marginal[g],
            covered: covered[g],
            total: total[g],
        })
        .collect();
    let mut rules = BudgetRules::default();
    rules.weights = weights.as_deref();
    rules.tiers = tiers.as_deref();
    rules.eligible = eligible.as_deref();
    let r = allocate_budget_with(&groups, budget, criterion, &rules)?;

    let mut out = Out::open(a.out.output.as_deref())?;
    let rows = match a.table {
        AllocateTable::Steps => {
            out.row(&["order", "group", "marginal", "covered", "lowest_share"])?;
            for (k, &g) in r.group.iter().enumerate() {
                out.row(&[
                    (k + 1).to_string(),
                    ids[g].clone(),
                    num(r.gain[k]),
                    num(r.covered[k]),
                    num(r.lowest_share[k]),
                ])?;
            }
            r.group.len()
        }
        AllocateTable::Groups => {
            let mut gained = vec![0.0; ids.len()];
            for (k, &g) in r.group.iter().enumerate() {
                gained[g] += r.gain[k];
            }
            out.row(&["group", "units", "gained", "covered", "share", "priority"])?;
            for (g, id) in ids.iter().enumerate() {
                let after = covered[g] + gained[g];
                let share = if !known {
                    f64::NAN
                } else if total[g] > 0.0 {
                    after / total[g]
                } else {
                    1.0
                };
                out.row(&[
                    id.clone(),
                    r.units[g].to_string(),
                    num(gained[g]),
                    num(after),
                    num(share),
                    opt(r.priority[g].map(|p| p + 1)),
                ])?;
            }
            ids.len()
        }
    };
    out.finish()?;
    ctx.progress(format!(
        "{}: {} of {budget} facilit{} given to {} of {} groups; {rows} rows",
        criterion.name(),
        r.group.len(),
        if budget == 1 { "y" } else { "ies" },
        r.units.iter().filter(|&&u| u > 0).count(),
        ids.len()
    ));
    Ok(())
}
