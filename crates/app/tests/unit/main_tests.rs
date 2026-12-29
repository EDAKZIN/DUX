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
    for step in 0..=MORPH_MS {
        let t = morph_progress(step);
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
    for step in 0..=MORPH_MS {
        let t = morph_progress(step);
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
    let prefer = Shape::new(96.0, 32.0, 16.0);
    assert_eq!(quantize_shape(Shape::SLIM, 1.0), prefer);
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
fn morph_usa_curva_suave_sin_salto_al_arrancar_ni_al_terminar() {
    assert_eq!(morph_progress(0), 0.0);
    assert!((morph_progress(MORPH_MS) - 1.0).abs() < 0.0001);
    assert_eq!(morph_progress(MORPH_MS + 500), morph_progress(MORPH_MS));
    let mut prev = 0.0;
    for step in 0..=MORPH_MS {
        let value = morph_progress(step);
        assert!(value >= prev, "no monótona en {step}");
        prev = value;
    }
    // Arranque y frenada progresivos: el primer y el último paso avanzan poco.
    assert!(morph_progress(1) < 0.001, "arranque brusco");
    assert!(1.0 - morph_progress(MORPH_MS - 1) < 0.01, "frenada brusca");
    let mid = morph_progress(MORPH_MS / 2);
    assert!(mid > 0.5 && mid < 1.0);
}

#[test]
fn animaciones_de_isla_apagan_el_tick_al_terminar() {
    use std::time::Duration;
    let t0 = Instant::now();
    let content = Anim::new(t0, 0.0, 1.0, CONTENT_ANIM_MS);
    let scroll = Anim::new(t0, 0.0, 120.0, SCROLL_ANIM_MS);
    let hovers: [Anim; HOVER_SLOTS] = std::array::from_fn(|_| Anim::settled(0.0));
    let mut hovers = hovers;
    hovers[0] = Anim::new(t0, 0.0, 1.0, HOVER_MS);
    assert!(island_motion_active(
        t0, false, false, &content, &scroll, &hovers
    ));
    assert!(scroll.value(t0 + Duration::from_millis(60)) > 0.0);
    assert!(!scroll.finished(t0 + Duration::from_millis(90)));
    let end = t0 + Duration::from_millis(CONTENT_ANIM_MS.max(SCROLL_ANIM_MS).max(HOVER_MS) as u64);
    assert_eq!(content.value(end), 1.0);
    assert_eq!(scroll.value(end), 120.0);
    assert!(
        !island_motion_active(end, false, false, &content, &scroll, &hovers),
        "sin animaciones en curso el tick debe apagarse"
    );
    assert!(island_motion_active(
        end, true, false, &content, &scroll, &hovers
    ));
    assert!(island_motion_active(
        end, false, true, &content, &scroll, &hovers
    ));
    // El hover sale con continuidad y termina en su destino.
    let t1 = t0 + Duration::from_millis(70);
    let mid = hovers[0].value(t1);
    assert!(mid > 0.0 && mid < 1.0);
    hovers[0].retarget(t1, 0.0, HOVER_MS);
    assert!((hovers[0].value(t1) - mid).abs() < 0.001);
    assert_eq!(
        hovers[0].value(t1 + Duration::from_millis(HOVER_MS as u64)),
        0.0
    );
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
fn cambio_de_primer_plano_solo_colapsa_si_es_otra_app() {
    // Otra app distinta de la ultima conocida cuenta como clic fuera.
    assert!(should_collapse_on_foreground(200, 100, false));
    // El foco de la propia isla (al escribir) y el retorno a la app anterior no colapsan.
    assert!(!should_collapse_on_foreground(300, 100, true));
    assert!(!should_collapse_on_foreground(100, 100, false));
    // Sin ventana en primer plano no se colapsa.
    assert!(!should_collapse_on_foreground(0, 100, false));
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
fn reafirmar_la_isla_solo_si_esta_visible_y_sin_bloqueos() {
    // (visible, oculta por presencia, pantalla completa, ventana propia abierta,
    //  ventana propia encima, motivo para reafirmar)
    // Pill o abierta, sin bloqueos y con motivo (abrir, cambiar pestaña, volver de
    // oculta, salir de Ajustes o sondeo): se reafirma.
    assert!(should_reassert(true, false, false, false, false, true));
    // Sin motivo (sondeo que no detectó nada) no se toca la ventana.
    assert!(!should_reassert(true, false, false, false, false, false));

    // Oculta por presencia o ventana no visible: nunca.
    assert!(!should_reassert(true, true, false, false, false, true));
    assert!(!should_reassert(false, false, false, false, false, true));

    // Juego o vídeo a pantalla completa: nunca, aunque haya motivo.
    assert!(!should_reassert(true, false, true, false, false, true));

    // Ajustes o vista previa abiertos: no se tapa la ventana propia; al cerrarla se
    // vuelve a llamar con el motivo activo.
    assert!(!should_reassert(true, false, false, true, false, true));
    assert!(should_reassert(true, false, false, false, false, true));

    // Una ventana propia (HUD, diálogo) por encima que se solapa con la isla: no se
    // reafirma por encima de ella.
    assert!(!should_reassert(true, false, false, false, true, true));
    // Un bloqueo manda aunque no haya motivo; ninguno de los dos por separado permite.
    for (hidden, fullscreen, open, above) in [
        (true, false, false, false),
        (false, true, false, false),
        (false, false, true, false),
        (false, false, false, true),
    ] {
        assert!(!should_reassert(
            false, hidden, fullscreen, open, above, true
        ));
        assert!(!should_reassert(
            true, hidden, fullscreen, open, above, true
        ));
    }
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
    // El resto de modulos mantiene 1 s y Musica su cadencia propia solo si suena.
    assert_eq!(module_tick_ms(false, false, true), Some(MODULE_TICK_MS));
    assert_eq!(module_tick_ms(true, true, true), Some(MUSIC_TICK_MS));
    assert_eq!(module_tick_ms(true, false, false), None);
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

#[test]
fn flechas_activan_el_foco_de_teclado_de_la_isla() {
    // Con la isla abierta y flechas activas, la isla toma foco aunque no haya campo de texto.
    assert!(island_needs_keyboard_focus(true, false, true));
    // Un campo de texto sigue tomando foco sin flechas.
    assert!(island_needs_keyboard_focus(true, true, false));
    // Sin flechas ni escritura, no se roba el foco.
    assert!(!island_needs_keyboard_focus(true, false, false));
    // Con la isla cerrada nunca se toma foco.
    assert!(!island_needs_keyboard_focus(false, true, true));
    assert!(!island_needs_keyboard_focus(false, false, true));
}

#[test]
fn resumen_formatea_porcentajes_velocidades_y_guiones() {
    i18n::set_language("es");
    assert_eq!(format_summary_percent(Some(24.4)), "24%");
    assert_eq!(format_summary_percent(Some(24.6)), "25%");
    assert_eq!(format_summary_percent(Some(0.0)), "0%");
    assert_eq!(format_summary_percent(Some(100.0)), "100%");
    assert_eq!(format_summary_percent(Some(124.0)), "100%");
    assert_eq!(format_summary_percent(Some(-3.0)), "0%");
    assert_eq!(format_summary_percent(None), "—");
    assert_eq!(format_summary_percent(Some(f32::NAN)), "—");

    assert_eq!(format_summary_speed(None), "—");
    assert_eq!(format_summary_speed(Some(f32::NAN)), "—");
    assert_eq!(format_summary_speed(Some(0.0)), "0 KB/s");
    assert_eq!(format_summary_speed(Some(0.5)), "512 KB/s");
    assert_eq!(format_summary_speed(Some(0.999)), "1023 KB/s");
    assert_eq!(format_summary_speed(Some(1.0)), "1 MB/s");
    assert_eq!(format_summary_speed(Some(1.23)), "1.2 MB/s");
    assert_eq!(format_summary_speed(Some(12.34)), "12.3 MB/s");
    assert_eq!(format_summary_speed(Some(123.4)), "123 MB/s");
    assert_eq!(format_summary_speed(Some(-2.0)), "0 KB/s");

    // Sin resumen: cinco indicadores en orden, todos sin dato ("—").
    let vacios = home_summary_tiles(None);
    assert_eq!(vacios.len(), 5);
    let labels: Vec<&str> = vacios.iter().map(|tile| tile.label.as_str()).collect();
    assert_eq!(labels, ["CPU", "Memoria", "Disco", "Red", "GPU"]);
    match &vacios[0].value {
        TileValue::Percent {
            text,
            fraction,
            missing,
            ..
        } => {
            assert_eq!(text, "—");
            assert_eq!(*fraction, None);
            assert!(*missing);
        }
        other => panic!("CPU inesperado: {other:?}"),
    }
    match &vacios[2].value {
        TileValue::Rate { text, missing } => {
            assert_eq!(text, "—");
            assert!(*missing);
        }
        other => panic!("Disco inesperado: {other:?}"),
    }
    match &vacios[3].value {
        TileValue::Net { down, up } => {
            assert!(down.is_none() && up.is_none());
        }
        other => panic!("Red inesperada: {other:?}"),
    }

    // Con datos: porcentajes enteros, nota de memoria, red con velocidades y GPU ausente.
    let summary = MetricsSummary {
        cpu: Some(23.6),
        ram: Some(63.2),
        ram_detail: Some("10.1 GB / 16 GB".into()),
        disk: Some(41.0),
        disk_read: Some(10.5),
        disk_write: Some(2.2),
        net_down: Some(1.23),
        net_up: Some(0.5),
        gpu: None,
    };
    let tiles = home_summary_tiles(Some(&summary));
    assert_eq!(tiles.len(), 5);
    match &tiles[0].value {
        TileValue::Percent {
            text,
            fraction,
            note,
            missing,
        } => {
            assert_eq!(text, "24%");
            assert!((fraction.unwrap() - 0.236).abs() < 0.001);
            assert!(note.is_none());
            assert!(!missing);
        }
        other => panic!("CPU inesperado: {other:?}"),
    }
    match &tiles[1].value {
        TileValue::Percent {
            text,
            fraction,
            note,
            missing,
        } => {
            assert_eq!(text, "63%");
            assert!((fraction.unwrap() - 0.632).abs() < 0.001);
            assert_eq!(note.as_deref(), Some("10.1 GB / 16 GB"));
            assert!(!missing);
        }
        other => panic!("Memoria inesperada: {other:?}"),
    }
    // Con porcentaje de uso, el disco lo prefiere frente a la E/S.
    match &tiles[2].value {
        TileValue::Percent { text, .. } => assert_eq!(text, "41%"),
        other => panic!("Disco inesperado: {other:?}"),
    }
    // La red guarda las velocidades ya formateadas; las flechas las pinta la isla.
    match &tiles[3].value {
        TileValue::Net { down, up } => {
            assert_eq!(down.as_deref(), Some("1.2 MB/s"));
            assert_eq!(up.as_deref(), Some("512 KB/s"));
        }
        other => panic!("Red inesperada: {other:?}"),
    }
    // GPU sin dato: "—" atenuado y sin barra.
    match &tiles[4].value {
        TileValue::Percent {
            text,
            fraction,
            missing,
            ..
        } => {
            assert_eq!(text, "—");
            assert_eq!(*fraction, None);
            assert!(*missing);
        }
        other => panic!("GPU inesperada: {other:?}"),
    }

    // Sin porcentaje de disco se muestra la E/S total (lectura + escritura) en MB/s.
    let mut sin_uso = summary.clone();
    sin_uso.disk = None;
    let tiles = home_summary_tiles(Some(&sin_uso));
    match &tiles[2].value {
        TileValue::Rate { text, missing } => {
            assert_eq!(text, "12.7 MB/s");
            assert!(!missing);
        }
        other => panic!("Disco sin uso inesperado: {other:?}"),
    }
    // Con una sola dirección de E/S se suma lo disponible; sin ninguna queda "—".
    sin_uso.disk_read = Some(5.0);
    sin_uso.disk_write = None;
    let tiles = home_summary_tiles(Some(&sin_uso));
    match &tiles[2].value {
        TileValue::Rate { text, missing } => {
            assert_eq!(text, "5 MB/s");
            assert!(!missing);
        }
        other => panic!("Disco solo lectura inesperado: {other:?}"),
    }
    sin_uso.disk_read = None;
    let tiles = home_summary_tiles(Some(&sin_uso));
    match &tiles[2].value {
        TileValue::Rate { text, missing } => {
            assert_eq!(text, "—");
            assert!(*missing);
        }
        other => panic!("Disco sin E/S inesperado: {other:?}"),
    }
    // Red sin ninguna dirección: ambos huecos vacíos (la isla pinta "—").
    let mut red = summary;
    red.net_down = None;
    red.net_up = None;
    let tiles = home_summary_tiles(Some(&red));
    match &tiles[3].value {
        TileValue::Net { down, up } => {
            assert!(down.is_none());
            assert!(up.is_none());
        }
        other => panic!("Red vacía inesperada: {other:?}"),
    }
}

#[test]
fn saludo_y_fecha_larga_segun_la_hora() {
    i18n::set_language("es");
    assert_eq!(greeting_key(0), "island.home.evening");
    assert_eq!(greeting_key(5), "island.home.evening");
    assert_eq!(greeting_key(6), "island.home.morning");
    assert_eq!(greeting_key(11), "island.home.morning");
    assert_eq!(greeting_key(12), "island.home.afternoon");
    assert_eq!(greeting_key(19), "island.home.afternoon");
    assert_eq!(greeting_key(20), "island.home.evening");
    assert_eq!(greeting_key(23), "island.home.evening");
    assert_eq!(greeting_key(24), greeting_key(0));
    assert_eq!(greeting_text(9), "Buenos días");
    assert_eq!(greeting_text(15), "Buenas tardes");
    assert_eq!(greeting_text(22), "Buenas noches");
    assert_eq!(long_date_text(4, 26, 12), "viernes, 26 de diciembre");
    assert_eq!(long_date_text(0, 1, 1), "lunes, 1 de enero");
    assert_eq!(long_date_text(6, 31, 12), "domingo, 31 de diciembre");
    assert_eq!(long_date_text(2, 15, 9), "miércoles, 15 de septiembre");
    // Índices fuera de rango no rompen.
    assert!(!long_date_text(9, 1, 14).is_empty());
}

fn local_ms(year: i32, month: u32, day: u32, hour: u32, minute: u32) -> i64 {
    chrono::Local
        .with_ymd_and_hms(year, month, day, hour, minute, 0)
        .single()
        .expect("fecha local válida")
        .timestamp_millis()
}

#[test]
fn proximos_eventos_filtra_ordena_y_topa() {
    i18n::set_language("es");
    let now = local_ms(2026, 12, 26, 10, 0);
    let events = vec![
        CalendarEvent::new(
            "Pasado",
            local_ms(2026, 12, 26, 9, 0),
            local_ms(2026, 12, 26, 9, 30),
        ),
        CalendarEvent::new(
            "Entrega",
            local_ms(2026, 12, 30, 10, 0),
            local_ms(2026, 12, 30, 11, 0),
        ),
        CalendarEvent::new(
            "Cena",
            local_ms(2026, 12, 26, 18, 0),
            local_ms(2026, 12, 26, 19, 0),
        ),
        CalendarEvent::new(
            "Médico",
            local_ms(2026, 12, 27, 9, 30),
            local_ms(2026, 12, 27, 10, 0),
        ),
        CalendarEvent::new(
            "Reunión",
            local_ms(2026, 12, 28, 10, 0),
            local_ms(2026, 12, 28, 11, 0),
        ),
        CalendarEvent::new(
            "Fuera de horizonte",
            local_ms(2027, 2, 1, 10, 0),
            local_ms(2027, 2, 1, 11, 0),
        ),
    ];
    let upcoming = upcoming_events(&events, now);
    // Excluye el pasado y lo que queda a más de 30 días; ordena y corta en 3.
    let titles: Vec<&str> = upcoming.iter().map(|event| event.title.as_str()).collect();
    assert_eq!(titles, ["Cena", "Médico", "Reunión"]);
    assert!(
        upcoming
            .windows(2)
            .all(|pair| pair[0].start_ms <= pair[1].start_ms)
    );

    // Un evento que empieza justo ahora cuenta; uno empezado antes no.
    let ahora = CalendarEvent::new("Ahora", now, now + 60_000);
    let reciente = CalendarEvent::new("Hace un minuto", now - 60_000, now + 60_000);
    let upcoming = upcoming_events(&[reciente.clone(), ahora], now);
    assert_eq!(upcoming.len(), 1);
    assert_eq!(upcoming[0].title, "Ahora");

    // Las recurrencias se expanden: diario desde ayer 18:00 con COUNT=3 da hoy y mañana.
    let mut diario = CalendarEvent::new(
        "Diario",
        local_ms(2026, 12, 25, 18, 0),
        local_ms(2026, 12, 25, 18, 30),
    );
    diario.rrule = Some("FREQ=DAILY;COUNT=3".into());
    let upcoming = upcoming_events(&[diario], now);
    let starts: Vec<i64> = upcoming.iter().map(|event| event.start_ms).collect();
    assert_eq!(
        starts,
        vec![local_ms(2026, 12, 26, 18, 0), local_ms(2026, 12, 27, 18, 0)]
    );

    // Sin eventos o solo con pasados no hay próximos.
    assert!(upcoming_events(&[], now).is_empty());
    assert!(upcoming_events(&[reciente], now).is_empty());

    // Un evento de día completo conserva la marca.
    let mut dia = CalendarEvent::new(
        "Festivo",
        local_ms(2026, 12, 27, 0, 0),
        local_ms(2026, 12, 28, 0, 0),
    );
    dia.all_day = true;
    let upcoming = upcoming_events(&[dia], now);
    assert_eq!(upcoming.len(), 1);
    assert!(upcoming[0].all_day);
}

#[test]
fn etiqueta_de_evento_es_relativa_a_hoy() {
    i18n::set_language("es");
    let now = local_ms(2026, 12, 26, 10, 0);
    let h24 = ClockFormat::H24;
    assert_eq!(
        event_when_label(local_ms(2026, 12, 26, 18, 0), now, false, h24),
        "Hoy 18:00"
    );
    assert_eq!(
        event_when_label(local_ms(2026, 12, 27, 9, 30), now, false, h24),
        "Mañana 09:30"
    );
    assert_eq!(
        event_when_label(local_ms(2026, 12, 29, 10, 0), now, false, h24),
        "mar 10:00"
    );
    assert_eq!(
        event_when_label(local_ms(2026, 12, 26, 0, 0), now, true, h24),
        "Hoy"
    );
    assert_eq!(
        event_when_label(local_ms(2026, 12, 27, 0, 0), now, true, h24),
        "Mañana"
    );
    assert_eq!(
        event_when_label(local_ms(2026, 12, 29, 0, 0), now, true, h24),
        "mar"
    );
    // Ayer ya no es "Hoy" (se muestra el día corto) y una marca inválida no rompe.
    assert_eq!(
        event_when_label(local_ms(2026, 12, 25, 10, 0), now, false, h24),
        "vie 10:00"
    );
    assert_eq!(event_when_label(i64::MAX, now, false, h24), "");
    // Con el reloj en 12 h la hora del evento también cambia.
    assert_eq!(
        event_when_label(local_ms(2026, 12, 26, 18, 0), now, false, ClockFormat::H12),
        "Hoy 6:00 PM"
    );
    assert_eq!(
        event_when_label(local_ms(2026, 12, 27, 9, 30), now, false, ClockFormat::H12),
        "Mañana 9:30 AM"
    );
    assert_eq!(
        event_when_label(local_ms(2026, 12, 29, 0, 0), now, true, ClockFormat::H12),
        "mar"
    );
}

#[test]
fn historial_de_recientes_con_tope() {
    i18n::set_language("es");
    let at = local_ms(2026, 12, 26, 12, 34);
    let finished = TaskEvent::Finished {
        id: TaskId(7),
        summary: Some("Listo: video.mp4".into()),
    };
    let item = recent_from_event(&finished, "Convertir vídeo", at).expect("terminal");
    assert_eq!(item.id, 7);
    assert_eq!(item.title, "Convertir vídeo");
    assert_eq!(item.status, RecentStatus::Finished);
    assert_eq!(item.time, "12:34");
    assert_eq!(item.detail.as_deref(), Some("Listo: video.mp4"));
    // Sin resumen: detalle de estado.
    let sin_resumen = TaskEvent::Finished {
        id: TaskId(7),
        summary: None,
    };
    assert_eq!(
        recent_from_event(&sin_resumen, "T", at)
            .unwrap()
            .detail
            .as_deref(),
        Some("Completada")
    );
    let fallo = TaskEvent::Failed {
        id: TaskId(8),
        error: "Sin conexión".into(),
    };
    let item = recent_from_event(&fallo, "Descargar", at).unwrap();
    assert_eq!(item.status, RecentStatus::Failed);
    assert_eq!(item.detail.as_deref(), Some("Sin conexión"));
    let cancelada = TaskEvent::Cancelled { id: TaskId(9) };
    let item = recent_from_event(&cancelada, "Unir", at).unwrap();
    assert_eq!(item.status, RecentStatus::Cancelled);
    assert_eq!(item.detail.as_deref(), Some("Cancelada"));
    // Eventos no terminales no entran al historial.
    let inicio = TaskEvent::Started {
        id: TaskId(1),
        title: "X".into(),
        module: "tools",
    };
    let progreso = TaskEvent::Progress {
        id: TaskId(1),
        fraction: Some(0.5),
        message: None,
    };
    assert!(recent_from_event(&inicio, "X", at).is_none());
    assert!(recent_from_event(&progreso, "X", at).is_none());
    // Tope: se guardan los últimos RECENT_MAX, el más nuevo al principio.
    let mut queue = VecDeque::new();
    for id in 1..=12u64 {
        let event = TaskEvent::Finished {
            id: TaskId(id),
            summary: Some(format!("ok {id}")),
        };
        push_recent(
            &mut queue,
            recent_from_event(&event, &format!("T{id}"), at).unwrap(),
        );
    }
    assert_eq!(RECENT_MAX, 8);
    assert_eq!(queue.len(), RECENT_MAX);
    let ids: Vec<u64> = queue.iter().map(|item| item.id).collect();
    assert_eq!(ids, vec![12, 11, 10, 9, 8, 7, 6, 5]);
    assert_eq!(queue.front().unwrap().time, "12:34");
}

#[test]
fn clima_compacto_desde_los_datos_de_varios() {
    i18n::set_language("es");
    let data = WeatherData {
        city: "Piura".into(),
        temp_c: 23.4,
        code: 0,
        ..Default::default()
    };
    let item = weather_item_from_data(&data).expect("clima");
    assert_eq!(item.temp, "23°");
    assert_eq!(item.city, "Piura");
    assert_eq!(item.condition, "Despejado");
    // Redondeo, negativos, -0 y ciudad vacía con respaldo.
    let frio = WeatherData {
        city: "  ".into(),
        temp_c: -2.6,
        code: 71,
        ..Default::default()
    };
    let item = weather_item_from_data(&frio).unwrap();
    assert_eq!(item.temp, "-3°");
    assert!(!item.city.trim().is_empty(), "ciudad de respaldo");
    assert_eq!(item.condition, "Nieve");
    let cero = WeatherData {
        city: "X".into(),
        temp_c: -0.4,
        code: 3,
        ..Default::default()
    };
    assert_eq!(weather_item_from_data(&cero).unwrap().temp, "0°");
    // Temperatura no finita: sin tarjeta de clima.
    let roto = WeatherData {
        city: "X".into(),
        temp_c: f64::NAN,
        ..Default::default()
    };
    assert!(weather_item_from_data(&roto).is_none());
    // Desactivado en Varios: aunque hubiera datos, no se muestra ni consulta nada.
    let dir = std::env::temp_dir().join(format!("dux-home-weather-{}", std::process::id()));
    let mut extras = AppConfig::default().extras;
    extras.weather_enabled = false;
    let panel = ExtrasPanel::new(dir.join("weather.json"), extras);
    assert!(weather_item_from(&panel).is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn desplazamiento_de_tareas_con_teclado_y_tamano_de_contenido() {
    assert_eq!(content_size_for(TabId::Home), (428.0, 238.0));
    assert_eq!(content_size_for(TabId::Running), (448.0, 224.0));
    let layout = pill::running_layout(content_size_for(TabId::Running), 8, 3);
    // 8*54 + 7*5 + 6 + 24 + 3*32 + 4 = 597 DIP; viewport 192; máximo 405.
    assert_eq!(layout.content_h, 597.0);
    assert_eq!(layout.viewport_h, 192.0);
    assert_eq!(layout.max_scroll, 405.0);
    assert_eq!(running_scroll_after(0.0, VK_DOWN, &layout), Some(54.0));
    assert_eq!(running_scroll_after(54.0, VK_DOWN, &layout), Some(108.0));
    assert_eq!(running_scroll_after(54.0, VK_UP, &layout), Some(0.0));
    assert_eq!(running_scroll_after(0.0, VK_UP, &layout), None);
    // RePág/AvPág: una página (viewport - paso = 138 DIP).
    assert_eq!(running_scroll_after(300.0, VK_PRIOR, &layout), Some(162.0));
    assert_eq!(running_scroll_after(30.0, VK_NEXT, &layout), Some(168.0));
    assert_eq!(running_scroll_after(300.0, VK_HOME, &layout), Some(0.0));
    assert_eq!(running_scroll_after(0.0, VK_END, &layout), Some(405.0));
    assert_eq!(running_scroll_after(405.0, VK_END, &layout), None);
    // Se acota al máximo y no se pasa.
    assert_eq!(running_scroll_after(400.0, VK_NEXT, &layout), Some(405.0));
    assert_eq!(running_scroll_after(405.0, VK_DOWN, &layout), None);
    // Teclas ajenas y valores no finitos.
    assert_eq!(running_scroll_after(0.0, VK_LEFT, &layout), None);
    assert_eq!(running_scroll_after(f32::NAN, VK_HOME, &layout), None);
    assert_eq!(running_scroll_after(f32::NAN, VK_DOWN, &layout), Some(54.0));
    // Sin desbordamiento no hay desplazamiento.
    let corto = pill::running_layout(content_size_for(TabId::Running), 1, 0);
    assert_eq!(corto.max_scroll, 0.0);
    assert_eq!(running_scroll_after(0.0, VK_DOWN, &corto), None);
    assert_eq!(running_scroll_after(0.0, VK_END, &corto), None);
}

#[test]
fn saludo_con_nombre_opcional() {
    let tarde = greeting_text(15);
    assert_eq!(tarde, "Buenas tardes");
    // Sin nombre (o solo espacios) el saludo no cambia.
    assert_eq!(greeting_with_name(&tarde, ""), "Buenas tardes");
    assert_eq!(greeting_with_name(&tarde, "   "), "Buenas tardes");
    // Con nombre se une con coma y espacio.
    assert_eq!(greeting_with_name(&tarde, "Juan"), "Buenas tardes, Juan");
    assert_eq!(
        greeting_with_name(&tarde, "  Juan  "),
        "Buenas tardes, Juan"
    );
    assert_eq!(
        greeting_with_name(&greeting_text(8), "María José"),
        "Buenos días, María José"
    );
    assert_eq!(
        greeting_with_name(&greeting_text(22), "Ana"),
        "Buenas noches, Ana"
    );
    // El nombre normalizado de la config encaja tal cual en el saludo.
    let mut config = AppConfig::default();
    config.home.name = dux_core::config::normalize_home_name("  Juan   Pérez  ");
    assert_eq!(
        greeting_with_name(&tarde, &config.home.name),
        "Buenas tardes, Juan Pérez"
    );
}

#[test]
fn bloques_de_inicio_respetan_ajustes_y_dependencias() {
    // Por defecto: los cuatro bloques activos.
    let all = home_blocks(&AppConfig::default());
    assert_eq!(
        all,
        HomeBlocks {
            summary: true,
            weather: true,
            events: true,
            tasks: true,
        }
    );
    // Cada toggle oculta solo su bloque.
    for (nombre, cambio) in [
        (
            "summary",
            (|c: &mut AppConfig| c.home.show_summary = false) as fn(&mut AppConfig),
        ),
        ("weather", |c: &mut AppConfig| c.home.show_weather = false),
        ("events", |c: &mut AppConfig| c.home.show_events = false),
        ("tasks", |c: &mut AppConfig| c.home.show_tasks = false),
    ] {
        let mut config = AppConfig::default();
        cambio(&mut config);
        let blocks = home_blocks(&config);
        assert_eq!(blocks.summary, nombre != "summary", "{nombre}");
        assert_eq!(blocks.weather, nombre != "weather", "{nombre}");
        assert_eq!(blocks.events, nombre != "events", "{nombre}");
        assert_eq!(blocks.tasks, nombre != "tasks", "{nombre}");
    }
    // Clima depende de Varios: desactivado allí, no cuenta aunque su toggle siga activo.
    let mut config = AppConfig::default();
    config.extras.weather_enabled = false;
    let blocks = home_blocks(&config);
    assert!(!blocks.weather);
    assert!(blocks.summary && blocks.events && blocks.tasks);
    // Próximos eventos depende de Calendario y Tareas de la pestaña Tareas (Apartados).
    let mut config = AppConfig::default();
    config.tabs.disabled = vec!["calendar".into()];
    let blocks = home_blocks(&config);
    assert!(!blocks.events);
    assert!(blocks.summary && blocks.weather && blocks.tasks);
    let mut config = AppConfig::default();
    config.tabs.disabled = vec!["running".into()];
    let blocks = home_blocks(&config);
    assert!(!blocks.tasks);
    assert!(blocks.summary && blocks.weather && blocks.events);
    // Todo apagado: ningún bloque visible.
    let mut config = AppConfig::default();
    config.home.show_summary = false;
    config.home.show_weather = false;
    config.home.show_events = false;
    config.home.show_tasks = false;
    assert_eq!(
        home_blocks(&config),
        HomeBlocks {
            summary: false,
            weather: false,
            events: false,
            tasks: false,
        }
    );
}

#[test]
fn temporizador_de_inicio_solo_con_bloques_que_refrescar() {
    let blocks = |summary, weather, events, tasks| HomeBlocks {
        summary,
        weather,
        events,
        tasks,
    };
    // Resumen activo: cadencia de 1 s (también refresca eventos si están).
    assert_eq!(
        home_timer_ms(true, blocks(true, true, true, true)),
        Some(HOME_REFRESH_MS)
    );
    assert_eq!(
        home_timer_ms(true, blocks(true, false, false, false)),
        Some(HOME_REFRESH_MS)
    );
    // Sin resumen pero con eventos: solo el TTL de eventos.
    assert_eq!(
        home_timer_ms(true, blocks(false, false, true, true)),
        Some(HOME_EVENTS_TTL_MS as u32)
    );
    // Solo clima o solo tareas: nada que refrescar periódicamente.
    assert_eq!(home_timer_ms(true, blocks(false, true, false, true)), None);
    assert_eq!(home_timer_ms(true, blocks(false, false, false, true)), None);
    assert_eq!(home_timer_ms(true, blocks(false, true, false, false)), None);
    assert_eq!(
        home_timer_ms(true, blocks(false, false, false, false)),
        None
    );
    // Con Inicio no visible nunca se arma.
    assert_eq!(home_timer_ms(false, blocks(true, true, true, true)), None);
}

#[test]
fn atajo_global_registra_la_combinacion_efectiva() {
    // Desactivado: no se registra nada aunque haya combinación configurada.
    let mut hotkeys = HotkeysConfig::default();
    assert_eq!(hotkey_shortcut_for(&hotkeys), None);
    hotkeys.global_open_shortcut = Some(HotkeyShortcut {
        modifiers: dux_core::config::HOTKEY_MOD_CONTROL | dux_core::config::HOTKEY_MOD_SHIFT,
        vk: 0x4B,
    });
    assert_eq!(hotkey_shortcut_for(&hotkeys), None);
    // Activado sin combinación: rige Ctrl+Alt+Espacio con MOD_NOREPEAT.
    hotkeys.global_open = true;
    hotkeys.global_open_shortcut = None;
    let effective = hotkey_shortcut_for(&hotkeys).expect("atajo por defecto");
    assert_eq!(effective, dux_core::config::DEFAULT_OPEN_SHORTCUT);
    let (modifiers, vk) = hotkey_registration(effective);
    assert_eq!(
        modifiers,
        dux_core::config::HOTKEY_MOD_CONTROL
            | dux_core::config::HOTKEY_MOD_ALT
            | dux_core::config::HOTKEY_MOD_NOREPEAT
    );
    assert_eq!(vk, dux_core::config::HOTKEY_VK_SPACE);
    // Activado con combinación propia: se registra esa con MOD_NOREPEAT añadido.
    hotkeys.global_open_shortcut = Some(HotkeyShortcut {
        modifiers: dux_core::config::HOTKEY_MOD_CONTROL
            | dux_core::config::HOTKEY_MOD_SHIFT
            | dux_core::config::HOTKEY_MOD_NOREPEAT,
        vk: 0x4B,
    });
    let effective = hotkey_shortcut_for(&hotkeys).expect("atajo configurado");
    let (modifiers, vk) = hotkey_registration(effective);
    assert_eq!(
        modifiers,
        dux_core::config::HOTKEY_MOD_CONTROL
            | dux_core::config::HOTKEY_MOD_SHIFT
            | dux_core::config::HOTKEY_MOD_NOREPEAT
    );
    assert_eq!(vk, 0x4B);
    assert_eq!(format_shortcut(effective), "Ctrl+Mayús+K");
}

#[test]
fn enlaces_a_ajustes_abren_su_seccion() {
    assert_eq!(settings_nav_target("home"), Some(dux_settings::NAV_HOME));
    assert_eq!(
        settings_nav_target("hotkeys"),
        Some(dux_settings::NAV_HOTKEYS)
    );
    assert_eq!(
        settings_nav_target("island"),
        Some(dux_settings::NAV_ISLAND)
    );
    assert_eq!(settings_nav_target("tabs"), Some(dux_settings::NAV_TABS));
    assert_eq!(
        settings_nav_target("extras"),
        Some(dux_settings::NAV_EXTRAS)
    );
    assert_eq!(
        settings_nav_target("general"),
        Some(dux_settings::NAV_GENERAL)
    );
    assert_eq!(
        settings_nav_target("screentime"),
        Some(dux_settings::NAV_SCREENTIME)
    );
    assert_eq!(settings_nav_target("about"), Some(dux_settings::NAV_ABOUT));
    assert_eq!(settings_nav_target("no-existe"), None);
}

#[test]
fn buscador_incluye_ajustes_de_inicio() {
    i18n::set_language("es");
    let service = build_search_service(&ToolRegistry::with_builtin());
    let provider = service
        .providers()
        .iter()
        .find(|provider| provider.kind() == dux_contracts::search::SearchKind::Setting)
        .expect("proveedor de ajustes");
    // Inicio y Atajos ya tienen traducción en los locales: se encuentran por su título visible.
    let results = provider.query("Inicio", 20);
    assert!(
        results.iter().any(|result| result.launch == "setting:home"),
        "el buscador debe encontrar Ajustes → Inicio"
    );
    let results = provider.query("Atajos", 20);
    assert!(
        results
            .iter()
            .any(|result| result.launch == "setting:hotkeys")
    );
}

/// Captura manual de Inicio (r22) por la app: `cargo test -p dux captura_inicio_r22 -- --ignored`.
/// (Las capturas completas por tema y combinación están en `dux-ui`.)
#[test]
#[ignore = "ejecuta --snapshot y deja las capturas generadas por la app"]
fn captura_inicio_r22() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../capturas-home-r22");
    std::fs::create_dir_all(&dir).expect("carpeta de capturas");
    snapshot_to(&dir.join("app-snapshot.png"), "es").expect("snapshot");
}

#[test]
fn carpeta_de_descargas_usa_el_ajuste_y_por_defecto_descargas() {
    let paths = Paths::from_env();
    let mut config = AppConfig::default();
    let elegida = PathBuf::from(r"D:\mis-descargas");
    config.downloads.directory = Some(elegida.clone());
    assert_eq!(downloads_dir(&paths, &config), elegida);

    // Sin ajuste: Downloads o Descargas del perfil (o la carpeta de datos de la app).
    config.downloads.directory = None;
    let por_defecto = downloads_dir(&paths, &config);
    assert!(por_defecto.is_absolute(), "{}", por_defecto.display());
    let nombre = por_defecto
        .file_name()
        .map(|name| name.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    assert!(
        nombre == "downloads" || nombre == "descargas",
        "carpeta por defecto inesperada: {}",
        por_defecto.display()
    );
}

#[test]
fn inicio_con_windows_se_sincroniza_con_el_registro() {
    let mut config = AppConfig::default();
    config.general.start_with_windows = false;
    // Si el registro coincide no hay nada que guardar.
    assert!(synced_start_with_windows(&config, false).is_none());
    // El instalador (o el usuario desde Windows) activó el inicio: manda el registro.
    let activado = synced_start_with_windows(&config, true).expect("activar");
    assert!(activado.general.start_with_windows);
    config.general.start_with_windows = true;
    assert!(synced_start_with_windows(&config, true).is_none());
    let desactivado = synced_start_with_windows(&config, false).expect("desactivar");
    assert!(!desactivado.general.start_with_windows);
    // El resto de la configuración se conserva.
    config.general.language = "en".into();
    let cambiado = synced_start_with_windows(&config, false).expect("desactivar");
    assert_eq!(cambiado.general.language, "en");
}
