use super::*;
use dux_platform::overlay::{center_in_view_px, point_in_rect_px};

#[test]
fn la_superposicion_arranca_apagada_en_la_sesion() {
    let settings = PerformanceSettings {
        overlay: true,
        ..Default::default()
    };
    let session = session_performance_settings(settings.clone());
    assert!(!session.overlay);
    // El resto de ajustes de la sesión se conservan intactos.
    assert_eq!(session.overlay_visible, settings.overlay_visible);
    assert_eq!(session.overlay_anchor, settings.overlay_anchor);
    assert_eq!(session.overlay_opacity, settings.overlay_opacity);
    assert_eq!(session.refresh_ms, settings.refresh_ms);
    assert_eq!(session.visible, settings.visible);
    // Con la superposición apagada no se capturan FPS al arrancar aunque FPS siga entre
    // las métricas del HUD; con la superposición activa y FPS visible sí se piden.
    assert!(!session.wants_fps_capture());
    let mut with_overlay = settings.clone();
    assert!(with_overlay.wants_fps_capture());
    with_overlay.overlay = false;
    assert!(!with_overlay.wants_fps_capture());
    // El helper es puro: no modifica el original (el archivo no se toca al arrancar).
    assert!(settings.overlay);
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
fn morph_centra_el_contenido_en_pixeles_enteros() {
    // Viewport fijo de 704 px (par): isla y contenido se centran en la misma columna de
    // píxeles (352), que con el viewport en x=608 es el píxel 960 de la pantalla.
    let view_w = 704;
    let view_left = 960 - view_w / 2;
    for width in [96, 460, 660, 700] {
        let origin = center_in_view_px(view_w, width);
        assert_eq!(origin % 2, 0, "origen impar para ancho {width}");
        assert_eq!(view_left + origin + width / 2, 960);
    }
    // Apertura cuantizada por fotograma: la región visible crece simétrica alrededor del
    // centro fijo y el contenido (tarjeta destino) no se desplaza entre fotogramas.
    let content_w = even_px(quantize_shape(Shape::for_tab(TabId::Home), 1.5).width, 1.5);
    let content_x = center_in_view_px(view_w, content_w);
    let mut prev = None;
    for step in 0..=240 {
        let t = ease_out_cubic(step as f32 / 240.0);
        let shape = Shape::lerp(Shape::SLIM, Shape::for_tab(TabId::Home), t);
        let win_w = even_px(quantize_shape(shape, 1.5).width, 1.5);
        let region_x = center_in_view_px(view_w, win_w);
        assert_eq!(region_x + win_w / 2, view_w / 2, "paso {step}");
        assert_eq!(content_x + content_w / 2, view_w / 2, "paso {step}");
        if win_w <= content_w {
            // El contenido cae centrado dentro de la región: recorte simétrico.
            let left_in_region = content_x - region_x;
            assert_eq!(
                left_in_region * 2 + content_w,
                win_w,
                "recorte asimetrico en el paso {step}"
            );
        }
        let center = view_left + content_x + content_w / 2;
        assert_eq!(center, 960, "paso {step}");
        if let Some(prev) = prev {
            assert_eq!(center, prev, "salto en el paso {step}");
        }
        prev = Some(center);
    }
    // Cierre: mismo viewport; la región se recoge simétrica sobre el contenido fijo (pill).
    let content_w_px = even_px(quantize_shape(Shape::SLIM, 1.5).width, 1.5);
    let content_x = center_in_view_px(view_w, content_w_px);
    for step in 0..=240 {
        let t = ease_out_cubic(step as f32 / 240.0);
        let shape = Shape::lerp(Shape::for_tab(TabId::Home), Shape::SLIM, t);
        let win_w = even_px(quantize_shape(shape, 1.5).width, 1.5);
        let region_x = center_in_view_px(view_w, win_w);
        assert_eq!(region_x + win_w / 2, view_w / 2, "cierre paso {step}");
        assert_eq!(
            content_x + content_w_px / 2,
            view_w / 2,
            "cierre paso {step}"
        );
        if win_w >= content_w_px {
            // La pill queda centrada dentro de la región en todos los fotogramas.
            let left_in_region = content_x - region_x;
            assert_eq!(
                left_in_region * 2 + content_w_px,
                win_w,
                "pill descentrada al cerrar en el paso {step}"
            );
        }
    }
    // La comprobación de clic fuera usa la región visible con 2 px de margen.
    assert!(point_in_rect_px((912, 8, 96, 24), 960, 12, 2));
    assert!(point_in_rect_px((912, 8, 96, 24), 910, 8, 2));
    assert!(!point_in_rect_px((912, 8, 96, 24), 900, 8, 2));
    assert!(!point_in_rect_px((912, 8, 96, 24), 960, 40, 2));
}

#[test]
fn formas_se_cuantizan_a_pixeles_enteros() {
    // A escala 1 el ancho par se conserva y el alto y el radio quedan enteros.
    assert_eq!(
        quantize_shape(Shape::SLIM, 1.0),
        Shape::new(96.0, 24.0, 12.0)
    );
    // Un ancho impar se lleva al par más cercano; el alto y el radio se redondean.
    assert_eq!(
        quantize_shape(Shape::new(101.0, 24.4, 12.6), 1.0),
        Shape::new(102.0, 24.0, 13.0)
    );
    // Cualquier forma queda en un número par de píxeles de ancho y entero en alto.
    for scale in [1.0, 1.25, 1.5, 2.0] {
        for dip in [84.0, 96.0, 97.3, 150.0, 460.0, 628.0, 700.0] {
            for height in [10.0, 24.3, 288.0, 398.7] {
                let shape = quantize_shape(Shape::new(dip, height, 28.0), scale);
                let px_w = (shape.width * scale).round() as i32;
                let px_h = (shape.height * scale).round() as i32;
                assert_eq!(px_w % 2, 0, "ancho {dip} @ {scale} -> {px_w}");
                assert!(px_h >= 1, "alto {height} @ {scale}");
                assert!((shape.width - dip).abs() <= 1.0, "ancho {dip} @ {scale}");
                assert!(
                    (shape.height - height).abs() <= 0.75,
                    "alto {height} @ {scale}"
                );
            }
        }
    }
    // Escala inválida se trata como 1.
    assert_eq!(quantize_shape(Shape::SLIM, f32::NAN), Shape::SLIM);
}

#[test]
fn ease_out_cubico_es_monotono_y_termina_en_uno() {
    assert_eq!(ease_out_cubic(0.0), 0.0);
    assert!((ease_out_cubic(0.5) - 0.875).abs() < 0.001);
    assert_eq!(ease_out_cubic(1.0), 1.0);
    assert_eq!(ease_out_cubic(-2.0), 0.0);
    assert_eq!(ease_out_cubic(3.0), 1.0);
    let mut prev = 0.0;
    for step in 0..240 {
        let value = ease_out_cubic(step as f32 / 240.0);
        assert!(value >= prev, "no monótona en {step}");
        assert!((0.0..=1.0).contains(&value));
        prev = value;
    }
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

#[test]
fn herramientas_usa_tick_rapido_solo_mientras_necesita_ticks() {
    // El debounce de Live/Instant y la animacion de progreso usan ~33 ms.
    assert_eq!(module_tick_ms(false, true, true), Some(TOOLS_TICK_MS));
    assert_eq!(TOOLS_TICK_MS, 33);
    // Sin ejecucion ni debounce no se arma temporizador.
    assert_eq!(module_tick_ms(false, true, false), None);
    // El resto de modulos mantiene 1 s y Musica su cadencia propia.
    assert_eq!(module_tick_ms(false, false, true), Some(MODULE_TICK_MS));
    assert_eq!(module_tick_ms(true, true, true), Some(MUSIC_TICK_MS));
    assert_eq!(module_tick_ms(false, false, false), None);
}

#[test]
fn flechas_recorren_solo_apartados_visibles_en_ciclo() {
    let visible = vec![TabId::Home, TabId::Tools, TabId::Music, TabId::Extras];
    // Avanza y retrocede en ciclo.
    assert_eq!(
        step_visible_tab(&visible, TabId::Home, 1),
        Some(TabId::Tools)
    );
    assert_eq!(
        step_visible_tab(&visible, TabId::Tools, 1),
        Some(TabId::Music)
    );
    assert_eq!(
        step_visible_tab(&visible, TabId::Extras, 1),
        Some(TabId::Home)
    );
    assert_eq!(
        step_visible_tab(&visible, TabId::Home, -1),
        Some(TabId::Extras)
    );
    assert_eq!(
        step_visible_tab(&visible, TabId::Extras, -1),
        Some(TabId::Music)
    );
    // Con la activa fuera de las visibles: la primera al avanzar, la ultima al retroceder.
    assert_eq!(
        step_visible_tab(&visible, TabId::Notes, 1),
        Some(TabId::Home)
    );
    assert_eq!(
        step_visible_tab(&visible, TabId::Notes, -1),
        Some(TabId::Extras)
    );
    // Lista vacia, una sola pestana y delta cero.
    assert_eq!(step_visible_tab(&[], TabId::Home, 1), None);
    assert_eq!(step_visible_tab(&[], TabId::Home, -1), None);
    let one = [TabId::Home];
    assert_eq!(step_visible_tab(&one, TabId::Home, 1), Some(TabId::Home));
    assert_eq!(step_visible_tab(&one, TabId::Home, -1), Some(TabId::Home));
    assert_eq!(step_visible_tab(&visible, TabId::Home, 0), None);
    // Las flechas solo mapean izquierda/derecha.
    assert_eq!(arrow_delta(VK_LEFT), Some(-1));
    assert_eq!(arrow_delta(VK_RIGHT), Some(1));
    assert_eq!(arrow_delta(VK_ESCAPE), None);
    assert_eq!(arrow_delta(VK_C), None);
}

#[test]
fn flechas_entre_apartados_respetan_ajuste_escritura_y_consumo() {
    let visible = vec![TabId::Home, TabId::Tools, TabId::Music];
    // Con el ajuste activo y sin escribir ni consumir, cambia de apartado.
    assert_eq!(
        arrow_target(&visible, TabId::Home, 1, true, false, false),
        Some(TabId::Tools)
    );
    assert_eq!(
        arrow_target(&visible, TabId::Home, -1, true, false, false),
        Some(TabId::Music)
    );
    // Desactivado (por defecto): no hace nada.
    assert_eq!(
        arrow_target(&visible, TabId::Home, 1, false, false, false),
        None
    );
    // Escribiendo en un campo: no cambia de apartado.
    assert_eq!(
        arrow_target(&visible, TabId::Tools, 1, true, true, false),
        None
    );
    // El modulo consumio la tecla (scroll, listas, etc.): no cambia de apartado.
    assert_eq!(
        arrow_target(&visible, TabId::Tools, 1, true, false, true),
        None
    );
    // En Inicio/Tareas no hay modulo que consuma: las flechas si cambian de apartado.
    let config = AppConfig::default();
    let visibles = visible_tabs(&config.tabs.disabled);
    assert_eq!(
        arrow_target(&visibles, TabId::Home, 1, true, false, false),
        Some(TabId::Running)
    );
    assert_eq!(
        arrow_target(&visibles, TabId::Home, -1, true, false, false),
        Some(TabId::Extras)
    );
    // Ambos atajos nacen desactivados; el atajo global usa Ctrl+Alt+Espacio.
    assert!(!config.hotkeys.global_open);
    assert!(!config.hotkeys.arrow_tabs);
    assert_eq!(dux_platform::overlay::HOTKEY_OPEN_MODIFIERS, 0x4003);
    assert_eq!(dux_platform::overlay::HOTKEY_OPEN_VK, 0x20);
}
