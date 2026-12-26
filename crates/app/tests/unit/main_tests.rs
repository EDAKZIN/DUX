use super::*;

#[test]
fn auto_colapso_solo_con_otra_app_y_sin_escritura() {
    // isla abierta, sin escribir, sin foco y el primer plano paso a otra app.
    assert!(should_auto_collapse(true, false, false, false, true));
    // la misma app que ya estaba delante al abrir la isla no la colapsa.
    assert!(!should_auto_collapse(true, false, false, false, false));
    // colapsada no hace nada.
    assert!(!should_auto_collapse(false, false, false, false, true));
    // escribiendo no se colapsa.
    assert!(!should_auto_collapse(true, true, false, false, true));
    // el overlay conserva el foco (teclado).
    assert!(!should_auto_collapse(true, false, true, false, true));
    // el primer plano es una ventana nuestra (Ajustes u otra).
    assert!(!should_auto_collapse(true, false, false, true, true));
}

#[test]
fn animacion_del_titulo_es_ease_out_y_termina_en_uno() {
    assert_eq!(title_progress(0), 0.0);
    assert!((title_progress(85) - 0.875).abs() < 0.001);
    assert_eq!(title_progress(TITLE_ANIM_MS), 1.0);
    assert_eq!(title_progress(500), 1.0);
    let mut prev = 0.0;
    for ms in 0..=TITLE_ANIM_MS {
        let value = title_progress(ms);
        assert!(value >= prev, "no monótona en {ms}");
        assert!((0.0..=1.0).contains(&value));
        prev = value;
    }
}

#[test]
fn recordatorios_no_se_repiten_y_podan_los_antiguos() {
    let mut reminded = HashSet::new();
    let reminder = CalendarReminder {
        event_id: "e1".into(),
        title: "Cita".into(),
        at_ms: 1_000_000,
    };
    let first = collect_reminder_toasts(&mut reminded, std::slice::from_ref(&reminder), 1_000_000)
        .expect("el primer aviso debe mostrarse");
    assert!(first.contains("Cita"), "texto inesperado: {first}");
    assert!(reminded.contains(&("e1".to_string(), 1_000_000)));
    // El mismo aviso en el siguiente tick no se repite.
    assert_eq!(
        collect_reminder_toasts(&mut reminded, std::slice::from_ref(&reminder), 1_030_000),
        None
    );
    // Otra ocurrencia del mismo evento sí avisa.
    let next = CalendarReminder {
        at_ms: 2_000_000,
        ..reminder
    };
    assert!(
        collect_reminder_toasts(&mut reminded, std::slice::from_ref(&next), 2_000_000).is_some()
    );
    // Pasadas 24 h, las entradas antiguas se podan; las recientes se conservan.
    let later = 1_000_000 + REMIND_KEEP_MS + 1;
    assert_eq!(collect_reminder_toasts(&mut reminded, &[], later), None);
    assert!(!reminded.contains(&("e1".to_string(), 1_000_000)));
    assert!(reminded.contains(&("e1".to_string(), 2_000_000)));
    assert!(reminded.len() <= 2);
}

#[test]
fn conmutador_de_rendimiento_resuelve_region_y_cabe() {
    assert_eq!(
        perf_section_for(PERF_SUB_OVERVIEW),
        Some(PerfSection::Overview)
    );
    assert_eq!(
        perf_section_for(PERF_SUB_PROCESSES),
        Some(PerfSection::Processes)
    );
    assert_eq!(
        perf_section_for(PERF_SUB_STORAGE),
        Some(PerfSection::Storage)
    );
    assert_eq!(perf_section_for("otra"), None);
    assert_eq!(perf_section_index(PerfSection::Overview), 0);
    assert_eq!(perf_section_index(PerfSection::Storage), 1);
    assert_eq!(perf_section_index(PerfSection::Processes), 2);
    let rect = perf_segmented_rect(628.0);
    assert_eq!(rect, Rect::new(14.0, 0.0, PERF_SEG_W, PERF_SEG_H));
    assert!(rect.x + rect.w <= 628.0 - 14.0);
    let narrow = perf_segmented_rect(160.0);
    assert!(narrow.w > 0.0 && narrow.x + narrow.w <= 160.0 - 14.0);

    // Las tres etiquetas más largas caben en su celda del conmutador embebido (628 DIP).
    let cell = rect.w / 3.0;
    assert!(cell >= 118.0, "celda demasiado estrecha: {cell}");
    use dux_platform::gfx::{BitmapTarget, dwrite_factory};
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let Ok(target) = BitmapTarget::new(628, 26) else {
        return;
    };
    let Ok(dwrite) = dwrite_factory() else {
        return;
    };
    let mut widths = Vec::new();
    let _ = target.draw(|rt| {
        dux_ui::paint_target(rt, &dwrite, 1.0, |painter| {
            for label in ["Resumen", "Almacenamiento", "Procesos"] {
                widths.push((label, painter.measure_text(label, 12.5, 600)));
            }
            Ok(())
        })
    });
    assert_eq!(widths.len(), 3);
    for (label, width) in widths {
        assert!(
            width <= cell - 8.0,
            "la etiqueta {label} ({width} DIP) no cabe en la celda de {cell} DIP"
        );
    }
}

#[test]
fn morph_centra_el_contenido_y_lo_ancla_arriba() {
    // Abriendo de pill 96 a Home 460: el contenido se corre a la izquierda para que su
    // centro caiga en el centro de la ventana actual.
    let (dx, dy) = morph_offset(96.0, 460.0);
    assert_eq!(dy, 0.0);
    assert!((dx + 182.0).abs() < 0.001);
    assert!((dx + 460.0 / 2.0 - 96.0 / 2.0).abs() < 0.001);
    // En un intermedio el centro sigue coincidiendo y nunca hay desplazamiento vertical.
    let (dx, dy) = morph_offset(200.0, 460.0);
    assert!((dx + 460.0 / 2.0 - 200.0 / 2.0).abs() < 0.001);
    assert_eq!(dy, 0.0);
    // Cerrando de Home 460 a pill 96: el contenido final (pill) queda centrado.
    let (dx, dy) = morph_offset(300.0, 96.0);
    assert!((dx - 102.0).abs() < 0.001);
    assert!((dx + 96.0 / 2.0 - 300.0 / 2.0).abs() < 0.001);
    assert_eq!(dy, 0.0);
    // En los extremos el desplazamiento es 0 (sin morph).
    assert_eq!(morph_offset(460.0, 460.0), (0.0, 0.0));
    assert_eq!(morph_offset(96.0, 96.0), (0.0, 0.0));
    // Trayectoria congruente: el mismo ancho intermedio mantiene el centro en ambos sentidos.
    for step in 0..=10 {
        let t = step as f32 / 10.0;
        let width = 96.0 + (460.0 - 96.0) * t;
        let (open, open_y) = morph_offset(width, 460.0);
        let (close, close_y) = morph_offset(width, 96.0);
        assert!((open + 230.0 - width / 2.0).abs() < 0.001);
        assert!((close + 48.0 - width / 2.0).abs() < 0.001);
        assert_eq!(open_y, 0.0);
        assert_eq!(close_y, 0.0);
    }
    // Valores no finitos no desplazan.
    assert_eq!(morph_offset(f32::NAN, 460.0), (0.0, 0.0));
    assert_eq!(morph_offset(300.0, f32::INFINITY), (0.0, 0.0));
}

#[test]
fn ease_out_cubico_es_monotono_y_termina_en_uno() {
    assert_eq!(ease_out_cubic(0.0), 0.0);
    assert!((ease_out_cubic(0.5) - 0.875).abs() < 0.001);
    assert_eq!(ease_out_cubic(1.0), 1.0);
    assert_eq!(ease_out_cubic(-2.0), 0.0);
    assert_eq!(ease_out_cubic(3.0), 1.0);
    let mut prev = 0.0;
    for step in 0..=240 {
        let value = ease_out_cubic(step as f32 / 240.0);
        assert!(value >= prev, "no monótona en {step}");
        assert!((0.0..=1.0).contains(&value));
        prev = value;
    }
    assert_eq!(lerp_f32(8.0, 0.0, 0.0), 8.0);
    assert_eq!(lerp_f32(8.0, 0.0, 0.5), 4.0);
    assert_eq!(lerp_f32(8.0, 0.0, 1.0), 0.0);
    assert_eq!(lerp_f32(8.0, 0.0, -1.0), 8.0);
    assert_eq!(lerp_f32(8.0, 0.0, 4.0), 0.0);
}

#[test]
fn formas_margenes_y_contenido_por_presencia() {
    assert_eq!(rest_shape(Presence::Compact), Shape::SLIM);
    assert_eq!(rest_shape(Presence::Notch), Shape::NOTCH);
    assert_eq!(rest_shape(Presence::Hidden), Shape::SLIM);
    assert_eq!(target_margin(Presence::Compact), TOP_MARGIN_DIP);
    assert_eq!(target_margin(Presence::Notch), 0.0);
    assert_eq!(target_margin(Presence::Hidden), TOP_MARGIN_DIP);
    // Abierta manda sobre la presencia; cerrada usa muesca o pill compacta.
    assert_eq!(pill_content(Presence::Compact, true), Content::Expanded);
    assert_eq!(pill_content(Presence::Notch, true), Content::Expanded);
    assert_eq!(pill_content(Presence::Compact, false), Content::Slim);
    assert_eq!(pill_content(Presence::Notch, false), Content::Notch);
}

#[test]
fn clic_fuera_colapsa_solo_si_la_isla_esta_abierta_y_el_clic_empieza_fuera() {
    assert!(should_collapse_on_click(true, false, true, false));
    assert!(!should_collapse_on_click(false, false, true, false));
    assert!(!should_collapse_on_click(true, true, true, false));
    assert!(!should_collapse_on_click(true, false, false, false));
    assert!(!should_collapse_on_click(true, false, true, true));
}

#[test]
fn histeresis_exige_dos_lecturas_iguales() {
    let mut gate = PresenceGate::new(Presence::Compact);
    assert_eq!(gate.on_reading(Presence::Notch, false), GateAction::Wait);
    // Un cambio transitorio de vuelta a la presencia aplicada no aplica nada.
    assert_eq!(gate.on_reading(Presence::Compact, false), GateAction::Idle);
    // Alternar sin dos iguales seguidas nunca aplica.
    for reading in [
        Presence::Notch,
        Presence::Compact,
        Presence::Notch,
        Presence::Compact,
    ] {
        assert_ne!(
            gate.on_reading(reading, false),
            GateAction::Apply(Presence::Notch)
        );
    }
    assert_eq!(gate.on_reading(Presence::Notch, false), GateAction::Wait);
    assert_eq!(
        gate.on_reading(Presence::Notch, false),
        GateAction::Apply(Presence::Notch)
    );
    assert_eq!(gate.on_reading(Presence::Notch, false), GateAction::Idle);
}

#[test]
fn histeresis_descarta_pendiente_y_respeta_bloqueo() {
    let mut gate = PresenceGate::new(Presence::Compact);
    assert_eq!(gate.on_reading(Presence::Notch, false), GateAction::Wait);
    // Volver a la presencia aplicada descarta la pendiente.
    assert_eq!(gate.on_reading(Presence::Compact, false), GateAction::Idle);
    assert_eq!(gate.on_reading(Presence::Notch, false), GateAction::Wait);
    assert_eq!(
        gate.on_reading(Presence::Notch, false),
        GateAction::Apply(Presence::Notch)
    );
    // Con la isla abierta o con foco no se aplica y se descarta la pendiente.
    assert_eq!(gate.on_reading(Presence::Compact, true), GateAction::Rearm);
    assert_eq!(gate.on_reading(Presence::Compact, false), GateAction::Wait);
    assert_eq!(
        gate.on_reading(Presence::Compact, false),
        GateAction::Apply(Presence::Compact)
    );
}

#[test]
fn la_muesca_solo_expande_si_el_ajuste_esta_activo() {
    // Pill compacta: siempre expande.
    assert!(can_expand(Presence::Compact, false, true));
    assert!(can_expand(Presence::Compact, false, false));
    // Muesca: solo con el ajuste activo.
    assert!(can_expand(Presence::Notch, false, true));
    assert!(!can_expand(Presence::Notch, false, false));
    // Oculta o ya abierta: nunca.
    assert!(!can_expand(Presence::Hidden, false, true));
    assert!(!can_expand(Presence::Compact, true, true));
    assert!(!can_expand(Presence::Notch, true, true));
}

#[test]
fn una_isla_abierta_solo_se_cierra_al_cambiar_a_muesca_u_ocultar() {
    // Abierta desde la pill: la muesca confirmada la cierra y ocultar también.
    assert!(closes_expanded_on_presence(
        true,
        Presence::Compact,
        Presence::Notch
    ));
    assert!(closes_expanded_on_presence(
        true,
        Presence::Compact,
        Presence::Hidden
    ));
    // Compacta a compacta no cierra (lo bloquea el gate, pero la regla lo respeta).
    assert!(!closes_expanded_on_presence(
        true,
        Presence::Compact,
        Presence::Compact
    ));
    // Abierta desde la muesca: mientras siga en muesca no se cierra.
    assert!(!closes_expanded_on_presence(
        true,
        Presence::Notch,
        Presence::Notch
    ));
    // Si saliera de la muesca a compacta tampoco se cierra por presencia.
    assert!(!closes_expanded_on_presence(
        true,
        Presence::Notch,
        Presence::Compact
    ));
    // Hacia muesca u ocultar desde muesca (ocultar) sí.
    assert!(closes_expanded_on_presence(
        true,
        Presence::Notch,
        Presence::Hidden
    ));
    // Cerrada nunca.
    assert!(!closes_expanded_on_presence(
        false,
        Presence::Compact,
        Presence::Notch
    ));
    assert!(!closes_expanded_on_presence(
        false,
        Presence::Compact,
        Presence::Hidden
    ));
}

#[test]
fn progreso_suavizado_persigue_el_objetivo_sin_pasarse() {
    // Sin tiempo no cambia; valores no finitos quedan en el objetivo.
    assert_eq!(smooth_progress(0.2, 0.8, 0.0), 0.2);
    assert_eq!(smooth_progress(0.2, 0.8, -5.0), 0.2);
    assert_eq!(smooth_progress(0.2, 0.8, f32::NAN), 0.2);
    // Un objetivo no finito se trata como 0 y uno actual no finito salta al objetivo.
    assert_eq!(smooth_progress(f32::NAN, 0.4, 33.0), 0.4);
    assert_eq!(
        smooth_progress(0.5, f32::NAN, 33.0),
        smooth_progress(0.5, 0.0, 33.0)
    );
    // Fuera de 0..=1 se limita antes de interpolar.
    assert_eq!(
        smooth_progress(2.0, 0.5, 33.0),
        smooth_progress(1.0, 0.5, 33.0)
    );
    // Un paso de 90 ms cubre ~63 % de la distancia (constante de tiempo).
    let next = smooth_progress(0.0, 1.0, PROGRESS_TAU_MS);
    assert!((next - 0.632).abs() < 0.01, "paso inesperado: {next}");
    // Pasos de 33 ms: monótono, sin sobrepasar y converge al objetivo.
    let mut value = 0.0;
    let mut prev = value;
    for _ in 0..120 {
        value = smooth_progress(value, 0.75, PROGRESS_TICK_MS as f32);
        assert!(value >= prev);
        assert!(value <= 0.75);
        prev = value;
    }
    assert!((value - 0.75).abs() < 0.001, "no converge: {value}");
    // También converge hacia abajo.
    let down = smooth_progress(0.7, 0.1, 120.0);
    assert!((0.1..0.7).contains(&down));
}

#[test]
fn arrastre_desde_cerrada_abre_y_al_salir_cierra() {
    let mut drop = DropMachine::new();
    // Pill compacta: el arrastre abre la isla como un clic.
    assert_eq!(drop.on_enter(Presence::Compact, false), DropAction::Open);
    assert!(drop.hovering);
    // Entrada repetida sin salida: no reinicia nada.
    assert_eq!(drop.on_enter(Presence::Notch, false), DropAction::None);
    // Salir cierra porque la abrimos nosotros.
    assert_eq!(drop.on_leave(), DropAction::Close);
    assert!(!drop.hovering);
    // Salir otra vez no hace nada.
    assert_eq!(drop.on_leave(), DropAction::None);
    // Muesca cerrada: tambien abre (el arrastre no depende del ajuste de clic).
    assert_eq!(drop.on_enter(Presence::Notch, false), DropAction::Open);
    // Soltar entrega las rutas y la isla queda abierta: salir despues no la cierra.
    assert_eq!(drop.on_drop(), DropAction::Deliver);
    assert!(!drop.hovering);
    assert_eq!(drop.on_leave(), DropAction::None);
}

#[test]
fn arrastre_con_isla_abierta_no_la_cierra_al_salir() {
    let mut drop = DropMachine::new();
    // Ya abierta antes del arrastre: entrar no pide abrir ni cambiar de pestana.
    assert_eq!(drop.on_enter(Presence::Compact, true), DropAction::None);
    assert!(drop.hovering);
    // Salir no la cierra.
    assert_eq!(drop.on_leave(), DropAction::None);
    assert!(!drop.hovering);
    // Con la isla abierta (p. ej. abierta por el arrastre), soltar entrega.
    assert_eq!(drop.on_enter(Presence::Compact, true), DropAction::None);
    assert_eq!(drop.on_drop(), DropAction::Deliver);
    assert_eq!(drop.on_leave(), DropAction::None);
}

#[test]
fn arrastre_oculto_se_ignora_hasta_salir() {
    let mut drop = DropMachine::new();
    // Oculta: ni abre ni entrega; se ignora hasta que el arrastre salga.
    assert_eq!(drop.on_enter(Presence::Hidden, false), DropAction::None);
    assert!(!drop.hovering);
    assert_eq!(drop.on_enter(Presence::Compact, false), DropAction::None);
    assert_eq!(drop.on_drop(), DropAction::None);
    // Tras salir de oculto, una entrada nueva vuelve a funcionar.
    assert_eq!(drop.on_enter(Presence::Hidden, false), DropAction::None);
    assert_eq!(drop.on_leave(), DropAction::None);
    assert_eq!(drop.on_enter(Presence::Compact, false), DropAction::Open);
    drop.reset();
    assert!(!drop.hovering);
    // Una suelta sin entrada previa (o tras reset) entrega igualmente.
    assert_eq!(drop.on_drop(), DropAction::Deliver);
}

#[test]
fn margen_al_abrir_por_arrastre() {
    // Desde la muesca se abre pegada al borde para no perder el puntero; desde la
    // pill, con el margen normal; un clic siempre usa el margen normal.
    assert_eq!(drag_open_margin(Presence::Notch), 0.0);
    assert_eq!(drag_open_margin(Presence::Compact), TOP_MARGIN_DIP);
    assert_eq!(drag_open_margin(Presence::Hidden), TOP_MARGIN_DIP);
    assert_eq!(expand_margin(), TOP_MARGIN_DIP);
    assert_eq!(target_margin(Presence::Notch), 0.0);
}

#[test]
fn estado_de_fps_inicial_y_transiciones_tras_el_resultado() {
    // Al arrancar no hay captura: estado inactivo aunque el backend no se conozca.
    assert_eq!(initial_fps_state(false, None), FpsUiState::Inactive);
    assert_eq!(
        initial_fps_state(false, Some(FpsBackend::FrameView)),
        FpsUiState::Inactive
    );
    // Si ya hubiera captura viva, se refleja con su fuente.
    assert_eq!(
        initial_fps_state(true, Some(FpsBackend::FrameView)),
        FpsUiState::Active {
            source: Some(FpsSource::FrameView)
        }
    );
    assert_eq!(
        initial_fps_state(true, Some(FpsBackend::PresentMon)),
        FpsUiState::Active {
            source: Some(FpsSource::PresentMon)
        }
    );
    assert_eq!(
        initial_fps_state(true, None),
        FpsUiState::Active { source: None }
    );
    assert_eq!(fps_source(FpsBackend::FrameView), FpsSource::FrameView);
    assert_eq!(fps_source(FpsBackend::PresentMon), FpsSource::PresentMon);

    // Arranque correcto: captura activa con la fuente del backend.
    assert_eq!(
        fps_outcome_state(FpsJob::Start, Ok(()), Some(FpsSource::FrameView)),
        FpsUiState::Active {
            source: Some(FpsSource::FrameView)
        }
    );
    assert_eq!(
        fps_outcome_state(FpsJob::Start, Ok(()), None),
        FpsUiState::Active { source: None }
    );
    // Arranque fallido: el error se conserva tal cual para que el panel lo mapee.
    let error =
        "PresentMon no pudo iniciar la captura: failed to start trace session: access denied";
    assert_eq!(
        fps_outcome_state(FpsJob::Start, Err(error.into()), None),
        FpsUiState::Failed(error.into())
    );
    // Parada: siempre vuelve a inactivo (con o sin error).
    assert_eq!(
        fps_outcome_state(FpsJob::Stop, Ok(()), None),
        FpsUiState::Inactive
    );
    assert_eq!(
        fps_outcome_state(FpsJob::Stop, Err("x".into()), None),
        FpsUiState::Inactive
    );
    // El mismo error produce el mensaje mapeado en el panel.
    assert_eq!(
        dux_performance::fps_error_key(error),
        "performance.fps.requires_admin"
    );
}

#[test]
fn ajustes_pinta_tiempo_de_pantalla_con_apps_y_acciones() {
    use dux_platform::gfx::{BitmapTarget, dwrite_factory};
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    i18n::set_language("es");

    let mut view = SettingsView::new(&AppConfig::default());
    assert_eq!(view.click(dux_settings::NAV_SCREENTIME), None);
    view.set_app_totals(vec![
        ("chrome".into(), 8100),
        ("spotify".into(), 2700),
        ("code".into(), 1800),
        ("explorer".into(), 900),
        ("discord".into(), 300),
    ]);
    // Oculta la primera app de actividad para poblar también la lista de ocultas.
    let next = view
        .click(dux_settings::SCREENTIME_HIDE)
        .expect("ocultar la primera app");
    assert_eq!(next.screentime.hidden_apps, vec!["chrome"]);

    let (width_dip, height_dip) = dux_settings::SIZE;
    let (width, height) = (width_dip as u32, height_dip as u32);
    assert_eq!((width, height), (820, 560));
    let Ok(dwrite) = dwrite_factory() else {
        return;
    };
    for theme in [Theme::dark(), Theme::light()] {
        let Ok(target) = BitmapTarget::new(width, height) else {
            return;
        };
        let Ok(hits) = target.draw(|render_target| {
            dux_ui::paint_target(render_target, &dwrite, 1.0, |painter| {
                view.draw(painter, &theme, (width_dip, height_dip))
            })
        }) else {
            return;
        };
        let regions = hits.regions();
        let hide: Vec<_> = regions
            .iter()
            .filter(|region| region.id == dux_settings::SCREENTIME_HIDE)
            .collect();
        let show: Vec<_> = regions
            .iter()
            .filter(|region| region.id == dux_settings::SCREENTIME_SHOW)
            .collect();
        assert_eq!(hide.len(), 4, "apps visibles en actividad");
        assert_eq!(show.len(), 1, "apps ocultas");
        assert_eq!(show[0].extra, 0);
        // Todos los botones caben en el área cliente y son clicables por su centro.
        for region in hide.iter().chain(show.iter()) {
            assert!(region.rect.x >= 0.0 && region.rect.y >= 0.0);
            assert!(region.rect.x + region.rect.w <= width_dip);
            assert!(region.rect.y + region.rect.h <= height_dip);
            let center_x = region.rect.x + region.rect.w / 2.0;
            let center_y = region.rect.y + region.rect.h / 2.0;
            let hit = hits
                .hit_region(center_x, center_y)
                .expect("el centro del botón debe ser clicable");
            assert_eq!(hit.id, region.id);
            assert_eq!(hit.extra, region.extra);
        }
        // Sin datos, las listas muestran sus estados vacíos y no registran botones.
        let mut empty = SettingsView::new(&AppConfig::default());
        empty.click(dux_settings::NAV_SCREENTIME);
        let Ok(empty_hits) = target.draw(|render_target| {
            dux_ui::paint_target(render_target, &dwrite, 1.0, |painter| {
                empty.draw(painter, &theme, (width_dip, height_dip))
            })
        }) else {
            return;
        };
        assert!(
            !empty_hits
                .regions()
                .iter()
                .any(|region| region.id == dux_settings::SCREENTIME_HIDE
                    || region.id == dux_settings::SCREENTIME_SHOW)
        );
    }
}
