//! Satellite maps — the automatic remainder of curated membership.
//!
//! Curated base maps ([`crate::core::curated_maps`]) claim the hand-drawn
//! spine of the world (streets, major outdoor areas). Everything mappable
//! that is *not* claimed decomposes into connected components of the
//! remaining room graph, and each component is a satellite map: the town
//! well, a bank interior, a treehouse — or an entire hunting ground Saga
//! has never baked. Nothing here is authored; when the curated set grows,
//! the decomposition just recomputes and satellites shrink or vanish.
//!
//! Identity is stable across recomputes: a satellite's key is derived from
//! the smallest game uid among its members (fallback: smallest room id),
//! so layout caches and overrides keyed by it survive mapdb rebuilds.

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::core::curated_maps::CuratedMaps;
use crate::core::mapdb::MapDb;

/// Components with fewer mappable rooms than this default get `tiny: true` —
/// consumers annotate the portal room on the base map instead of minting a
/// one-room map.
pub const DEFAULT_MIN_ROOMS: usize = 2;

/// One boundary crossing between a satellite and the world outside it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Portal {
    /// Room id inside the satellite.
    pub inside: u32,
    /// Room id on the other side of the edge.
    pub outside: u32,
    /// Curated map slug the outside room belongs to, when it is covered.
    /// `None` means the outside room is another satellite's member (the two
    /// components touch only through covered rooms otherwise, so this is
    /// rare but possible via one-way edges).
    pub base_map: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Satellite {
    /// Stable key: `sat-<min uid>` or `satid-<min room id>`.
    pub key: String,
    /// Auto display name — override material, never identity.
    pub name: String,
    /// Member room ids, ascending.
    pub room_ids: Vec<u32>,
    pub portals: Vec<Portal>,
    /// Below the min-rooms threshold: annotate, don't map.
    pub tiny: bool,
}

#[derive(Debug, Clone, Default)]
pub struct SatelliteIndex {
    pub satellites: BTreeMap<String, Satellite>,
}

impl SatelliteIndex {
    /// Decompose the un-curated remainder of the mappable world.
    pub fn build(db: &MapDb, curated: &CuratedMaps, min_rooms: usize) -> Self {
        let uid_index = curated.uid_index();
        let covered_map_of = |id: u32| -> Option<&str> {
            let room = db.room(id)?;
            room.uid.iter().find_map(|uid| uid_index.get(uid).copied())
        };

        // All mappable room ids, plus an undirected adjacency over them.
        // wayto is directed; a satellite reachable only via a one-way "go
        // trapdoor" still belongs to the component, so edges count both ways.
        let mut mappable: Vec<u32> = Vec::new();
        let mut adjacency: HashMap<u32, Vec<u32>> = HashMap::new();
        let locations: Vec<&str> = db.locations().collect();
        for location in &locations {
            for room in db.rooms(location).unwrap_or(&[]) {
                mappable.push(room.id);
                for &target in room.wayto.keys() {
                    if db.location_of_room_id(target).is_some() {
                        adjacency.entry(room.id).or_default().push(target);
                        adjacency.entry(target).or_default().push(room.id);
                    }
                }
            }
        }
        mappable.sort_unstable();

        let uncovered: HashSet<u32> = mappable
            .iter()
            .copied()
            .filter(|&id| covered_map_of(id).is_none())
            .collect();

        // BFS components over uncovered rooms, seeded in ascending id order
        // so member lists and traversal are deterministic.
        let mut visited: HashSet<u32> = HashSet::new();
        let mut components: Vec<Vec<u32>> = Vec::new();
        for &seed in &mappable {
            if !uncovered.contains(&seed) || visited.contains(&seed) {
                continue;
            }
            let mut members = Vec::new();
            let mut queue = std::collections::VecDeque::from([seed]);
            visited.insert(seed);
            while let Some(id) = queue.pop_front() {
                members.push(id);
                let mut neighbors: Vec<u32> = adjacency
                    .get(&id)
                    .map(|n| n.iter().copied().collect())
                    .unwrap_or_default();
                neighbors.sort_unstable();
                for next in neighbors {
                    if uncovered.contains(&next) && visited.insert(next) {
                        queue.push_back(next);
                    }
                }
            }
            members.sort_unstable();
            components.push(members);
        }

        let mut satellites: BTreeMap<String, Satellite> = BTreeMap::new();
        let mut map_of_room: HashMap<u32, String> = HashMap::new();
        for members in components {
            let member_set: HashSet<u32> = members.iter().copied().collect();

            let mut portals: Vec<Portal> = Vec::new();
            let mut seen: HashSet<(u32, u32)> = HashSet::new();
            for &id in &members {
                for &other in adjacency.get(&id).map(Vec::as_slice).unwrap_or(&[]) {
                    if member_set.contains(&other) || !seen.insert((id, other)) {
                        continue;
                    }
                    portals.push(Portal {
                        inside: id,
                        outside: other,
                        base_map: covered_map_of(other).map(str::to_string),
                    });
                }
            }
            portals.sort_by_key(|p| (p.inside, p.outside));

            let key = satellite_key(db, &members);
            let name = satellite_name(db, &members);
            for &id in &members {
                map_of_room.insert(id, key.clone());
            }
            let tiny = members.len() < min_rooms;
            satellites.insert(
                key.clone(),
                Satellite {
                    key,
                    name,
                    room_ids: members,
                    portals,
                    tiny,
                },
            );
        }

        Self { satellites }
    }
}

/// `sat-<min uid>` over every member uid; uid-less components fall back to
/// `satid-<min room id>`. Min-uid is the most durable anchor: if Simu later
/// bakes part of the component, the smallest uid usually remains inside.
fn satellite_key(db: &MapDb, members: &[u32]) -> String {
    let min_uid = members
        .iter()
        .filter_map(|&id| db.room(id))
        .flat_map(|room| room.uid.iter().copied())
        .min();
    match min_uid {
        Some(uid) => format!("sat-{uid}"),
        None => format!("satid-{}", members.first().copied().unwrap_or(0)),
    }
}

/// Dominant mapdb location of the members, suffixed with the lowest-id
/// room's title when the component is only part of that location:
/// "Wehnimer's Landing: Town Well". A component that IS its whole location
/// (an area Saga hasn't baked at all) just keeps the location name.
fn satellite_name(db: &MapDb, members: &[u32]) -> String {
    let mut counts: HashMap<&str, usize> = HashMap::new();
    for &id in members {
        if let Some(location) = db.location_of_room_id(id) {
            *counts.entry(location).or_default() += 1;
        }
    }
    let Some((&location, _)) = counts
        .iter()
        .max_by_key(|(loc, n)| (**n, std::cmp::Reverse(*loc)))
    else {
        return format!("Satellite {}", members.first().copied().unwrap_or(0));
    };
    let location_total = db.rooms(location).map(<[_]>::len).unwrap_or(0);
    if members.len() >= location_total {
        return location.to_string();
    }
    let title = members
        .first()
        .and_then(|&id| db.room(id))
        .and_then(|room| room.title.first())
        .map(|t| t.trim_matches(['[', ']']).to_string())
        .unwrap_or_default();
    if title.is_empty() {
        location.to_string()
    } else {
        format!("{location}: {title}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Real-world decomposition report. Ignored by default; run with
    /// `VELLUM_MAPDB=<map-*.json> SAGA_RESOURCES_DIR=<dir> cargo test
    /// real_world_decomposition -- --ignored --nocapture` to see how the
    /// live world actually splits.
    #[test]
    #[ignore]
    fn real_world_decomposition_report() {
        let Ok(mapdb_path) = std::env::var("VELLUM_MAPDB") else {
            eprintln!("set VELLUM_MAPDB to a Lich map-*.json");
            return;
        };
        let layouts =
            crate::core::curated_maps::find_saga_layouts(None).expect("no Saga install found");
        let curated = crate::core::curated_maps::extract_from_saga(&layouts).unwrap();
        let db = MapDb::load(std::path::Path::new(&mapdb_path)).unwrap();
        let index = SatelliteIndex::build(&db, &curated, DEFAULT_MIN_ROOMS);

        let total: usize = index.satellites.values().map(|s| s.room_ids.len()).sum();
        let tiny = index.satellites.values().filter(|s| s.tiny).count();
        let with_portals = index
            .satellites
            .values()
            .filter(|s| s.portals.iter().any(|p| p.base_map.is_some()))
            .count();
        println!(
            "curated: {} maps / {} uids; satellites: {} ({} tiny, {} portal into a base map), {} rooms total",
            curated.maps.len(),
            curated.coverage_len(),
            index.satellites.len(),
            tiny,
            with_portals,
            total,
        );
        let mut biggest: Vec<&Satellite> = index.satellites.values().collect();
        biggest.sort_by_key(|s| std::cmp::Reverse(s.room_ids.len()));
        for sat in biggest.iter().take(25) {
            println!(
                "  {:<12} {:>5} rooms  {:>3} portals  {}",
                sat.key,
                sat.room_ids.len(),
                sat.portals.len(),
                sat.name
            );
        }
        let sizes = [1usize, 2, 5, 10, 50, 200, usize::MAX];
        let mut last = 0usize;
        for &cap in &sizes {
            let n = index
                .satellites
                .values()
                .filter(|s| s.room_ids.len() > last && s.room_ids.len() <= cap)
                .count();
            println!(
                "  size {:>4}..{:<10} {n}",
                last + 1,
                if cap == usize::MAX {
                    "up".into()
                } else {
                    cap.to_string()
                }
            );
            last = cap;
        }
    }
}
