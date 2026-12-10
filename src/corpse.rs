//! Corpse: quando un giocatore muore, le sue cose finiscono in una cassa nel punto della morte
//! (doppia se non entrano in 27 caselle) invece di volare per terra. In chat, solo a lui, le
//! coordinate in rosso con la dimensione. Gira sul server (in singolo: il server interno).

use mod_api::text::TextStyle;
use mod_api::*;

use crate::title_case;

/// Caselle di una cassa singola.
pub(crate) const CHEST_SLOTS: usize = 27;

/// Aggiornamento "normale" di un blocco, come `/setblock`: avvisa i vicini e i client.
fn flags() -> BlockUpdateFlags {
    BlockUpdateFlags::NEIGHBORS | BlockUpdateFlags::CLIENTS
}

/// Messaggio rosso, solo al giocatore morto: "X, Y, Z (Dimensione)".
pub fn tell_death_position(host: &mut dyn ServerHost, uuid: u128) {
    let Some(player) = host.player(uuid) else { return };
    let Some(pos) = player.entity().position(host) else { return };
    let dimension = player
        .dimension(host)
        .map(|dim| dimension_name(dim.namespace(), dim.path()))
        .unwrap_or_default();
    let line = format!(
        "{}, {}, {} ({dimension})",
        pos[0].floor() as i64,
        pos[1].floor() as i64,
        pos[2].floor() as i64
    );
    let mut red = TextStyle::default();
    red.color = Some("red".into());
    let _ = player.tell(host, Text::literal(line).with_style(red));
}

/// "minecraft:the_nether" -> "Nether" (e simili). Le dimensioni delle mod: nome leggibile.
fn dimension_name(namespace: &str, path: &str) -> String {
    match (namespace, path) {
        ("minecraft", "overworld") => "Overworld".into(),
        ("minecraft", "the_nether") => "Nether".into(),
        ("minecraft", "the_end") => "End".into(),
        _ => title_case(path),
    }
}

/// Se a morire e' un giocatore con qualcosa da far cadere, mette tutto in una cassa e svuota la
/// lista di cio' che cade. Se qualcosa va storto (nessun posto libero...) non tocca nulla e gli
/// oggetti cadono come in vanilla: meglio per terra che persi.
pub fn drops_into_chest(host: &mut dyn ServerHost, event: &mut LivingDropsEvent<'_>) {
    if event.player.is_none() {
        return; // e' morta una creatura, non un giocatore
    }
    // CONCETTO RUST - `clone`: copiamo gli oggetti, la lista originale resta all'evento finche'
    // non siamo sicuri che la cassa sia piena.
    let stacks: Vec<ItemStack> = event.drops.iter().map(|drop| drop.stack.clone()).collect();
    if stacks.is_empty() {
        return; // keepInventory o inventario vuoto: niente cassa
    }
    // Il corpo del giocatore dall'id dell'entita' dell'evento: funziona anche per i giocatori
    // "finti" (quelli dei game test), che `host.player(uuid)` non trova.
    let Some(body) = host.entity(event.entity) else { return };
    let Some(level) = body.level(host) else { return };
    let Some(pos) = body.position(host) else { return };
    let mut at = [pos[0].floor() as i32, pos[1].floor() as i32, pos[2].floor() as i32];
    // Morto nel vuoto o sopra il tetto del mondo: la cassa va al limite piu' vicino.
    if let Some((min_y, height)) = level.height(host) {
        at[1] = at[1].clamp(min_y, min_y + height - 1);
    }
    if place_chest(host, level, at, &stacks) {
        event.drops.clear();
    }
}

/// Cerca il posto libero piu' vicino a `at` e ci mette la cassa (o la cassa doppia) piena.
pub(crate) fn place_chest(host: &mut dyn ServerHost, level: LevelRef, at: [i32; 3], stacks: &[ItemStack]) -> bool {
    let double = stacks.len() > CHEST_SLOTS;
    if stacks.len() > 2 * CHEST_SLOTS {
        return false; // non succede con l'inventario vanilla (41 caselle): lasciamo cadere tutto
    }
    for offset in search_offsets() {
        let pos = add(at, offset);
        if !replaceable(host, level, pos) {
            continue;
        }
        if !double {
            return put_chest(host, level, &[(pos, "north", "single")], &[stacks]);
        }
        // Cassa doppia. Nel gioco la meta' "left" ha la compagna a destra di chi la guarda:
        // guardando a nord la compagna e' a est (x+1), guardando a est e' a sud (z+1).
        // La meta' "right" mostra le prime 27 caselle (la riga in alto del menu).
        for (step, facing) in [([1, 0, 0], "north"), ([0, 0, 1], "east")] {
            let partner = add(pos, step);
            if replaceable(host, level, partner) {
                let (first, rest) = stacks.split_at(CHEST_SLOTS);
                return put_chest(host, level, &[(partner, facing, "right"), (pos, facing, "left")], &[first, rest]);
            }
        }
    }
    false
}

/// Piazza le meta' della cassa e le riempie. Se qualcosa fallisce rimette i blocchi di prima.
fn put_chest(
    host: &mut dyn ServerHost,
    level: LevelRef,
    halves: &[([i32; 3], &str, &str)],
    contents: &[&[ItemStack]],
) -> bool {
    let mut before = Vec::new();
    let mut ok = true;
    for &(pos, facing, kind) in halves {
        let Some(old) = level.block_state(host, pos) else { ok = false; break };
        // Nell'acqua la cassa nasce "bagnata" (come quando la piazzi tu sott'acqua).
        let wet = old.block().id(host) == "minecraft:water";
        let name = format!("minecraft:chest[facing={facing},type={kind},waterlogged={wet}]");
        let placed = host
            .block_state_id(&name)
            .is_some_and(|chest| matches!(level.set_block(host, pos, chest, flags()), Ok(true)));
        if !placed {
            ok = false;
            break;
        }
        before.push((pos, old));
    }
    if ok {
        // CONCETTO RUST - `zip`: scorre due liste insieme, a coppie (meta' della cassa, oggetti).
        ok = halves.iter().zip(contents).all(|(&(pos, _, _), items)| fill(host, level, pos, items));
    }
    if !ok {
        for (pos, old) in before {
            let _ = level.set_block(host, pos, old, flags());
        }
    }
    ok
}

/// Scrive gli oggetti nella cassa come farebbe `/data merge block`: {Items:[{Slot:0b,id:..,count:..}]}.
fn fill(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3], items: &[ItemStack]) -> bool {
    let Some(chest) = host.block_entity(level, pos) else { return false };
    let mut list = Vec::new();
    for (slot, stack) in items.iter().enumerate() {
        let Some(mut nbt) = stack.to_nbt(host) else { return false };
        nbt.insert("Slot".into(), Tag::Byte(slot as i8));
        list.push(Tag::Compound(nbt));
    }
    let mut data = Compound::new();
    data.insert("Items".into(), Tag::List(list));
    matches!(chest.merge_data(host, data), Ok(true))
}

/// Un posto dove si puo' mettere la cassa: aria, acqua, lava, erba alta, neve sottile...
/// (il tag vanilla `minecraft:replaceable`), dentro i limiti del mondo e in un chunk caricato.
fn replaceable(host: &dyn Host, level: LevelRef, pos: [i32; 3]) -> bool {
    if !level.is_loaded(host, pos) || level.in_world_bounds(host, pos) != Some(true) {
        return false;
    }
    level
        .block_state(host, pos)
        .and_then(|state| host.block_in_tag(state.block(), "minecraft:replaceable"))
        .unwrap_or(false)
}

/// Gli spostamenti da provare, dal piu' vicino: prima il punto esatto, poi sopra, poi attorno
/// (fino a 2 blocchi di lato e da 1 sotto a 2 sopra).
fn search_offsets() -> Vec<[i32; 3]> {
    let mut offsets = Vec::new();
    for dy in -1..=2 {
        for dx in -2..=2 {
            for dz in -2..=2 {
                offsets.push([dx, dy, dz]);
            }
        }
    }
    // CONCETTO RUST - `sort_by_key` con una tupla: ordina per distanza, a parita' preferisce
    // salire piuttosto che scendere (`dy < 0` vale `false` < `true`, e `-dy` mette prima chi sale).
    offsets.sort_by_key(|&[dx, dy, dz]| (dx * dx + dy * dy + dz * dz, dy < 0, -dy));
    offsets
}

fn add(a: [i32; 3], b: [i32; 3]) -> [i32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prima_il_punto_esatto_poi_sopra() {
        let offsets = search_offsets();
        assert_eq!(offsets[0], [0, 0, 0]);
        assert_eq!(offsets[1], [0, 1, 0]);
        assert_eq!(offsets.len(), 5 * 5 * 4);
    }

    #[test]
    fn nomi_delle_dimensioni() {
        assert_eq!(dimension_name("minecraft", "overworld"), "Overworld");
        assert_eq!(dimension_name("minecraft", "the_nether"), "Nether");
        assert_eq!(dimension_name("minecraft", "the_end"), "End");
        assert_eq!(dimension_name("altra_mod", "cielo_viola"), "Cielo Viola");
    }
}
