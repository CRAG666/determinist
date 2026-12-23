use crate::graph::Graph;

/// Whether a changed spec only forbids behaviour the verified spec allowed. Such a
/// change cannot be noticed by an invariant, so it does not count as a survivor.
pub fn only_restricts(changed: &Graph, verified: &Graph) -> bool {
    if changed.initial == verified.initial && changed.steps == verified.steps {
        return false;
    }
    changed.initial.is_subset(&verified.initial)
        && changed.steps.iter().all(|(step, targets)| {
            verified
                .steps
                .get(step)
                .is_some_and(|allowed| targets.is_subset(allowed))
        })
}
