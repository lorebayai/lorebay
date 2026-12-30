use super::GoalError;
use super::change::{Draft, preserve_check, text_words};

pub(super) fn reverse(
    current: &mut Draft,
    before: &Draft,
    approved: &Draft,
) -> Result<(), GoalError> {
    macro_rules! fields {
        ($($field:ident),* $(,)?) => { $(if before.terms.$field != approved.terms.$field {
            current.terms.$field.clone_from(&before.terms.$field);
        })* };
    }
    fields!(title, outcome, constraints,);
    if current.terms.period.is_none() {
        fields!(deadline, cadence,);
    }
    if before.terms.budget_amount != approved.terms.budget_amount
        || before.terms.budget_unit != approved.terms.budget_unit
        || before.terms.budget_words != approved.terms.budget_words
    {
        current.terms.budget_amount = before.terms.budget_amount;
        current
            .terms
            .budget_unit
            .clone_from(&before.terms.budget_unit);
        current
            .terms
            .budget_words
            .clone_from(&before.terms.budget_words);
    }
    reverse_checks(current, before, approved)?;
    if let Some(gates) = current.terms.gates.as_array_mut()
        && let Some(added) = approved.terms.gates.as_array()
    {
        gates.retain(|g| {
            !added.iter().any(|a| {
                a["id"] == g["id"]
                    && before
                        .terms
                        .gates
                        .as_array()
                        .is_none_or(|old| !old.iter().any(|b| b["id"] == a["id"]))
            })
        });
    }
    Ok(())
}

fn reverse_checks(current: &mut Draft, before: &Draft, approved: &Draft) -> Result<(), GoalError> {
    for after in &approved.checks {
        let old = before.checks.iter().find(|c| c.check_id == after.check_id);
        let Some(old) = old else {
            current.checks.retain(|c| c.check_id != after.check_id);
            continue;
        };
        if let Some(check) = current
            .checks
            .iter_mut()
            .find(|c| c.check_id == after.check_id)
        {
            let previous = check.clone();
            macro_rules! check_fields {
                ($($field:ident),+ $(,)?) => {
                    if $(old.$field != after.$field)||+ {
                        $(check.$field.clone_from(&old.$field);)+
                    }
                };
            }
            check_fields!(wording);
            check_fields!(evidence_needed);
            check_fields!(
                kind,
                target_name,
                target_unit,
                target_direction,
                target_baseline,
                target_value,
                decider_person_id
            );
            let evidence = check.evidence_needed.as_ref().map(text_words).transpose()?;
            check.wording_version = 0;
            preserve_check(&previous, check, &evidence)?;
        }
    }
    for old in before
        .checks
        .iter()
        .filter(|old| !approved.checks.iter().any(|c| c.check_id == old.check_id))
    {
        if !current.checks.iter().any(|c| c.check_id == old.check_id) {
            let mut restored = old.clone();
            restored.wording_version = 0;
            current.checks.push(restored);
        }
    }
    Ok(())
}
