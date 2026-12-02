//! SolidCraft exporter plugin: Shaper Origin cut files (SVG) from flat parts, like the Shaper
//! Utilities add-in for Autodesk Fusion. See README.md.

pub mod geom;
pub mod svg;

#[cfg(target_arch = "wasm32")]
mod plugin {
    wit_bindgen::generate!({ path: "wit", world: "exporter-plugin" });

    use crate::{geom, svg};
    use craft::plugin::log::{Level, log};
    use craft::plugin::types::{CommandFailure, FieldFailure, PluginError};
    use craft::plugin::{commands, control};
    use exports::craft::plugin::formats_provider::Guest;
    use serde_json::{Value, json};

    struct Exporter;

    enum FaceKey {
        Name(String),
        Index(u64),
    }

    fn invalid(field: &str, reason: impl ToString) -> PluginError {
        PluginError::InvalidInput(FieldFailure { field: field.into(), reason: reason.to_string() })
    }

    fn run(command: &str, args: Value) -> Result<Value, PluginError> {
        let reply = commands::run(command, &args.to_string())?;
        serde_json::from_str(&reply).map_err(|e| PluginError::CommandFailed(CommandFailure { command: command.into(), reason: e.to_string() }))
    }

    fn v3(v: &Value) -> Option<geom::V3> {
        let a = v.as_array()?;
        Some([a.first()?.as_f64()?, a.get(1)?.as_f64()?, a.get(2)?.as_f64()?])
    }

    /// The body's mesh, coarsening the chord tolerance until it fits the host's transfer budget.
    fn mesh(body: &str, tolerance: f64) -> Result<geom::Mesh, PluginError> {
        let mut tol = tolerance;
        for attempt in 0..6 {
            match run("model.mesh", json!({"body": body, "tolerance": tol})) {
                Ok(m) => {
                    if attempt > 0 {
                        log(Level::Warn, &format!("{body}: curves were exported with a {tol:.3} mm chord tolerance so the mesh fits"));
                    }
                    let positions = m["positions"].as_array().map(|a| a.iter().filter_map(v3).collect()).unwrap_or_default();
                    let triangles = m["triangles"]
                        .as_array()
                        .map(|a| {
                            a.iter()
                                .filter_map(|t| {
                                    let t = t.as_array()?;
                                    Some([t.first()?.as_u64()? as u32, t.get(1)?.as_u64()? as u32, t.get(2)?.as_u64()? as u32])
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    return Ok(geom::Mesh { positions, triangles });
                }
                Err(PluginError::CommandFailed(f)) if f.reason.contains("budget") => tol *= 2.5,
                Err(e) => return Err(e),
            }
        }
        Err(PluginError::Unsupported(format!("{body} is too detailed to export: its mesh doesn't fit even at a {tol:.2} mm tolerance")))
    }

    fn side(name: &str) -> Option<geom::V3> {
        Some(match name {
            "+Z" => [0.0, 0.0, 1.0],
            "-Z" => [0.0, 0.0, -1.0],
            "+Y" => [0.0, 1.0, 0.0],
            "-Y" => [0.0, -1.0, 0.0],
            "+X" => [1.0, 0.0, 0.0],
            "-X" => [-1.0, 0.0, 0.0],
            _ => return None,
        })
    }

    impl Guest for Exporter {
        fn export_file(slot: String, options: String) -> Result<Vec<u8>, PluginError> {
            if slot != "svg" {
                return Err(invalid("slot", format!("no export slot `{slot}`")));
            }
            let o: Value = serde_json::from_str(if options.trim().is_empty() { "{}" } else { &options }).map_err(|e| invalid("options", e))?;
            let units = match o["units"].as_str().unwrap_or("mm") {
                "mm" => svg::Units::Mm,
                "in" => svg::Units::In,
                u => return Err(invalid("units", format!("`{u}` is not mm or in"))),
            };
            let side_opt = o["side"].as_str().unwrap_or("auto");
            let forced = match side_opt {
                "auto" | "" => None,
                s => Some(side(s).ok_or_else(|| invalid("side", format!("`{s}` is not auto, +Z, -Z, +Y, -Y, +X or -X")))?),
            };
            // A face picked in the dialog ({type: face, body, index, point}) or named ("F2:top").
            let face: Option<(Option<String>, FaceKey)> = match &o["face"] {
                Value::String(f) if !f.trim().is_empty() => Some((None, FaceKey::Name(f.trim().to_string()))),
                Value::Array(picks) if !picks.is_empty() => {
                    let p = &picks[0];
                    let index = p["index"].as_u64().ok_or_else(|| invalid("face", "pick a face"))?;
                    Some((p["body"].as_str().map(str::to_string), FaceKey::Index(index)))
                }
                Value::Object(_) => {
                    let index = o["face"]["index"].as_u64().ok_or_else(|| invalid("face", "pick a face"))?;
                    Some((o["face"]["body"].as_str().map(str::to_string), FaceKey::Index(index)))
                }
                _ => None,
            };
            let tolerance = o["tolerance"].as_f64().unwrap_or(0.05);
            if !(tolerance.is_finite() && tolerance > 0.0) {
                return Err(invalid("tolerance", "must be a positive number of mm"));
            }
            let gap = o["spacing"].as_f64().unwrap_or(10.0).max(0.0);
            let pockets = o["pockets"].as_bool().unwrap_or(true);
            let extend = o["extend_pockets"].as_bool().unwrap_or(true);
            let mut wanted: Vec<String> = match &o["bodies"] {
                Value::Array(a) => a.iter().filter_map(|b| b.as_str().or_else(|| b["name"].as_str())).map(str::to_string).collect(),
                v => v.as_str().unwrap_or("").split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect(),
            };
            if let Some((Some(b), _)) = &face {
                if wanted.is_empty() {
                    wanted.push(b.clone());
                }
            }

            let doc = run("document.inspect", json!({}))?;
            let all: Vec<(String, bool)> = doc["bodies"]
                .as_array()
                .map(|a| a.iter().filter_map(|b| Some((b["name"].as_str()?.to_string(), b["visible"].as_bool().unwrap_or(true)))).collect())
                .unwrap_or_default();
            let bodies: Vec<String> = if wanted.is_empty() {
                all.iter().filter(|b| b.1).map(|b| b.0.clone()).collect()
            } else {
                for w in &wanted {
                    if !all.iter().any(|b| &b.0 == w) {
                        return Err(invalid("bodies", format!("there is no body `{w}`")));
                    }
                }
                wanted
            };
            if bodies.is_empty() {
                return Err(PluginError::Unsupported("the design has no visible bodies to export".into()));
            }
            if face.is_some() && bodies.len() != 1 {
                return Err(invalid("face", "a face can be chosen only when exporting one body: name it in Bodies"));
            }

            let mut parts = Vec::new();
            let mut notes = Vec::new();
            for (i, body) in bodies.iter().enumerate() {
                if control::cancelled() {
                    return Err(PluginError::Cancelled);
                }
                control::progress(i as f32 / bodies.len() as f32, &format!("Reading {body}"));
                let m = mesh(body, tolerance)?;
                let (n, top) = if let Some((_, key)) = &face {
                    let faces = run("model.faces", json!({"body": body}))?;
                    let found = faces["faces"].as_array().and_then(|a| {
                        a.iter().find(|x| match key {
                            FaceKey::Name(f) => x["name"].as_str() == Some(f),
                            FaceKey::Index(i) => x["index"].as_u64() == Some(*i),
                        })
                    });
                    let f = match key {
                        FaceKey::Name(f) => f.clone(),
                        FaceKey::Index(i) => format!("#{i}"),
                    };
                    let found = found.ok_or_else(|| invalid("face", format!("{body} has no face {f}")))?;
                    let n = v3(&found["plane_normal"])
                        .ok_or_else(|| PluginError::Unsupported(format!("the chosen face {f} is not flat: pick the flat top face of the part")))?;
                    let p = v3(&found["point"]).or_else(|| v3(&found["centroid"])).unwrap_or([0.0; 3]);
                    (n, Some(n[0] * p[0] + n[1] * p[1] + n[2] * p[2]))
                } else if let Some(n) = forced {
                    (n, None)
                } else {
                    (geom::auto_direction(&m).ok_or_else(|| PluginError::Unsupported(format!("{body} has no flat faces")))?, None)
                };
                let part = geom::part(&m, n, top, pockets, extend).map_err(|e| PluginError::Unsupported(format!("{body}: {e}")))?;
                notes.push(format!(
                    "{body}: cut from the side facing [{:.3}, {:.3}, {:.3}], stock {:.3} mm thick",
                    n[0], n[1], n[2], part.thickness
                ));
                for w in &part.warnings {
                    log(Level::Warn, &format!("{body}: {w}"));
                    notes.push(format!("{body}: {w}"));
                }
                parts.push((body.clone(), part));
            }
            control::progress(1.0, "Writing SVG");
            let named: Vec<svg::Named> = parts.iter().map(|(name, part)| svg::Named { name, part }).collect();
            Ok(svg::write(&named, units, gap, &notes).into_bytes())
        }
    }

    export!(Exporter);
}
