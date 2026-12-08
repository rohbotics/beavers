use std::collections::{BTreeMap, BTreeSet};

use super::*;

/// Resolve a complete rooted DAG. Missing ancestors and malformed histories are
/// errors; remote pending-object handling is intentionally outside this API.
pub fn resolve(revisions: &[ContactRevision]) -> Result<EffectiveContact> {
    let roots: Vec<_> = revisions
        .iter()
        .filter(|r| matches!(r.change, RevisionOperation::Create { .. }))
        .collect();
    if roots.len() != 1 {
        return Err(CoreError::Invalid(
            "history requires exactly one creation revision".into(),
        ));
    }
    let root = roots[0];
    let identity = root.creation_identity().expect("creation variant");
    let mut by_id = BTreeMap::new();
    for revision in revisions {
        if revision.contact_id != identity.id || revision.format_version != FORMAT_VERSION {
            return Err(CoreError::Invalid(
                "revision contact/format mismatch".into(),
            ));
        }
        if by_id.insert(revision.id, revision).is_some() {
            return Err(CoreError::Invalid("duplicate revision ID".into()));
        }
        if revision.parents.windows(2).any(|p| p[0] >= p[1]) {
            return Err(CoreError::Invalid(
                "parents must be unique and sorted by UUID bytes".into(),
            ));
        }
    }
    if !root.parents.is_empty() || root.author_station_id != identity.owner_station_id {
        return Err(CoreError::Invalid("invalid initial revision".into()));
    }
    let mut children: BTreeMap<RevisionId, Vec<RevisionId>> = BTreeMap::new();
    let mut indegree = BTreeMap::new();
    for revision in revisions {
        if revision.id != root.id && revision.parents.is_empty() {
            return Err(CoreError::Invalid("multiple initial revisions".into()));
        }
        indegree.insert(revision.id, revision.parents.len());
        for parent in &revision.parents {
            if !by_id.contains_key(parent) {
                return Err(CoreError::NotFound("revision parent"));
            }
            children.entry(*parent).or_default().push(revision.id);
        }
    }
    let mut ready = BTreeSet::from([root.id]);
    let mut visited = 0;
    while let Some(id) = ready.pop_first() {
        visited += 1;
        for child in children.get(&id).into_iter().flatten() {
            let remaining = indegree.get_mut(child).expect("validated child");
            *remaining -= 1;
            if *remaining == 0 {
                ready.insert(*child);
            }
        }
    }
    if visited != revisions.len() {
        return Err(CoreError::Invalid(
            "cyclic or disconnected revision history".into(),
        ));
    }
    let heads: Vec<_> = by_id
        .keys()
        .filter(|id| !children.contains_key(id))
        .copied()
        .collect();
    let winner = heads
        .iter()
        .find(|id| by_id[id].author_station_id == identity.owner_station_id)
        .or_else(|| heads.first())
        .ok_or(CoreError::NotFound("revision head"))?;
    let snapshot = by_id[winner].change.snapshot().cloned();
    Ok(EffectiveContact {
        identity,
        selected_revision: *winner,
        heads,
        snapshot,
        resolver_version: RESOLVER_VERSION,
    })
}
