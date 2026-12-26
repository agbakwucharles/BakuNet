use super::devices::collect;
use crate::{
    error::{AppError, Result},
    models::*,
};
use rusqlite::{Connection, params};

pub fn positions(c: &Connection, network_id: &str) -> Result<Vec<Position>> {
    collect(c, "SELECT node_id,x,y FROM topo_positions WHERE network_id=?1", [network_id], |r| {
        Ok(Position { id: r.get(0)?, x: r.get(1)?, y: r.get(2)? })
    })
}

pub fn save_positions(c: &Connection, network_id: &str, list: &[Position]) -> Result<()> {
    if list.len() > 10_000 || list.iter().any(|p| !p.x.is_finite() || !p.y.is_finite() || p.id.len() > 100) {
        return Err(AppError::validation("Invalid layout"));
    }
    for p in list {
        c.prepare_cached("INSERT INTO topo_positions(network_id,node_id,x,y) VALUES(?1,?2,?3,?4) ON CONFLICT(network_id,node_id) DO UPDATE SET x=?3,y=?4")?
            .execute(params![network_id, p.id, p.x, p.y])?;
    }
    Ok(())
}

pub fn clear_positions(c: &Connection, network_id: &str) -> Result<()> {
    c.execute("DELETE FROM topo_positions WHERE network_id=?1", [network_id])?;
    Ok(())
}

pub fn links(c: &Connection, network_id: &str) -> Result<Vec<TopoLink>> {
    collect(c, "SELECT id,source,target,label,medium,provenance FROM topo_links WHERE network_id=?1", [network_id], |r| {
        Ok(TopoLink { id: r.get(0)?, source: r.get(1)?, target: r.get(2)?, label: r.get(3)?, medium: r.get(4)?, provenance: r.get(5)? })
    })
}

pub fn add_link(c: &Connection, network_id: &str, l: &TopoLink) -> Result<()> {
    if l.source == l.target {
        return Err(AppError::validation("A device cannot be linked to itself"));
    }
    let duplicate: bool = c.query_row(
        "SELECT EXISTS(SELECT 1 FROM topo_links WHERE provenance='manual' AND ((source=?1 AND target=?2) OR (source=?2 AND target=?1)))",
        [&l.source, &l.target],
        |r| r.get(0),
    )?;
    if duplicate {
        return Err(AppError::new(crate::error::ErrorKind::Conflict, "Those devices are already linked"));
    }
    let medium =
        if ["ethernet", "fiber", "wifi", "virtual", "other"].contains(&l.medium.as_str()) { l.medium.as_str() } else { "ethernet" };
    c.execute(
        "INSERT INTO topo_links(id,network_id,source,target,label,medium,provenance) VALUES(?1,?2,?3,?4,?5,?6,'manual')",
        params![new_id(), network_id, l.source, l.target, l.label.trim(), medium],
    )?;
    Ok(())
}

/// LLDP links are replaced wholesale on each sync, so links that disappeared do not linger.
pub fn replace_lldp(c: &Connection, network_id: &str, integration_id: &str, links: &[(String, String, String)]) -> Result<()> {
    c.execute("DELETE FROM topo_links WHERE integration_id=?1", [integration_id])?;
    for (a, b, label) in links.iter().filter(|(a, b, _)| a != b) {
        c.execute(
            "INSERT INTO topo_links(id,network_id,source,target,label,medium,provenance,integration_id) VALUES(?1,?2,?3,?4,?5,'ethernet','lldp',?6)",
            params![new_id(), network_id, a, b, label, integration_id],
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{Db, devices};

    #[test]
    fn layout_and_links_persist() {
        let db = Db::memory().unwrap();
        db.with(|c| {
            let n = devices::upsert_network(c, None, None, "10.0.0.0/24", "LAN")?.id;
            let mk = |name: &str| {
                devices::create_manual(
                    c,
                    &n,
                    &ManualDevice { name: name.into(), ip: None, mac: None, category: None, notes: String::new() },
                )
                .unwrap()
                .id
            };
            let (a, b) = (mk("switch"), mk("nas"));
            save_positions(c, &n, &[Position { id: a.clone(), x: 1.0, y: 2.0 }])?;
            save_positions(c, &n, &[Position { id: a.clone(), x: 3.0, y: 4.0 }])?;
            let p = positions(c, &n)?;
            assert_eq!((p.len(), p[0].x), (1, 3.0));
            assert!(save_positions(c, &n, &[Position { id: a.clone(), x: f64::NAN, y: 0.0 }]).is_err());
            let link = |s: &str, t: &str| TopoLink {
                id: String::new(),
                source: s.into(),
                target: t.into(),
                label: "port 3".into(),
                medium: "evil".into(),
                provenance: "lldp".into(),
            };
            add_link(c, &n, &link(&a, &b))?;
            assert!(add_link(c, &n, &link(&b, &a)).is_err());
            assert!(add_link(c, &n, &link(&a, &a)).is_err());
            // The caller cannot pass off a manual link as a verified one.
            let l = links(c, &n)?;
            assert_eq!((l[0].provenance.as_str(), l[0].medium.as_str()), ("manual", "ethernet"));
            c.execute("DELETE FROM devices WHERE id=?1", [&b])?;
            assert!(links(c, &n)?.is_empty());
            clear_positions(c, &n)?;
            assert!(positions(c, &n)?.is_empty());
            Ok(())
        })
        .unwrap();
    }
}
