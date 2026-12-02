#[cfg(windows)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let reader = deadlock_reader::Reader::attach()?;
    if let Some(error) = reader.schema_error() {
        return Err(format!("Runtime schema unavailable: {error}").into());
    }
    let snapshot = reader.live_snapshot()?.ok_or("No game snapshot")?;
    if snapshot.context != deadlock_reader::snapshot::Context::Match {
        return Err("A match is required".into());
    }
    let entities = reader.entities()?;
    let pickups = entities.of_class("C_Citadel_Pickup_Modifier");
    println!("game_seconds={:?}", snapshot.timers.match_time);
    for pickup in pickups {
        let subclass = reader.field_u32(pickup.instance, "C_BaseEntity", "m_nSubclassID");
        let origin = reader
            .field_ptr(pickup.instance, "C_BaseEntity", "m_pGameSceneNode")
            .and_then(|node| reader.field_vec3(node, "CGameSceneNode", "m_vecAbsOrigin"));
        println!("subclass_id={subclass:?} world_origin={origin:?}");
    }
    Ok(())
}

#[cfg(not(windows))]
fn main() -> std::process::ExitCode {
    eprintln!("This diagnostic requires a Windows Deadlock client.");
    std::process::ExitCode::FAILURE
}
