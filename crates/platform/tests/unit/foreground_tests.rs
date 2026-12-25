use super::*;

const MONITOR: RECT = RECT {
    left: 0,
    top: 0,
    right: 1920,
    bottom: 1080,
};
const BAND: i32 = 100;

fn rect(left: i32, top: i32, right: i32, bottom: i32) -> RECT {
    RECT {
        left,
        top,
        right,
        bottom,
    }
}

fn info(rect: RECT, zoomed: bool, framed: bool) -> WindowInfo {
    WindowInfo {
        rect,
        zoomed,
        framed,
        topmost: false,
        tool: false,
        shell: false,
    }
}

#[test]
fn maximizada_con_marco_reduce_pero_no_oculta() {
    let maximized = info(rect(-8, -8, 1928, 1088), true, true);
    let state = classify(&maximized, MONITOR, BAND);
    assert_eq!(
        state,
        ForegroundState {
            fullscreen: false,
            covered: true
        }
    );
}

#[test]
fn ventana_sin_marco_que_llena_el_monitor_es_pantalla_completa() {
    let borderless = info(rect(0, 0, 1920, 1080), false, false);
    assert_eq!(
        classify(&borderless, MONITOR, BAND),
        ForegroundState {
            fullscreen: true,
            covered: true
        }
    );
    let zoomed_borderless = info(rect(0, 0, 1920, 1080), true, false);
    assert!(classify(&zoomed_borderless, MONITOR, BAND).fullscreen);
}

#[test]
fn ventana_pequena_o_flotante_no_tapa_la_isla() {
    let small = info(rect(400, 200, 900, 600), false, true);
    assert_eq!(classify(&small, MONITOR, BAND), ForegroundState::default());

    let pinned = WindowInfo {
        topmost: true,
        ..info(rect(1400, 700, 1900, 1000), false, true)
    };
    assert_eq!(classify(&pinned, MONITOR, BAND), ForegroundState::default());

    let floating_bar = WindowInfo {
        tool: true,
        ..info(rect(0, 0, 1920, 60), false, true)
    };
    assert_eq!(
        classify(&floating_bar, MONITOR, BAND),
        ForegroundState::default()
    );
}

#[test]
fn la_pantalla_completa_ignora_ventanas_flotantes() {
    let pip = WindowInfo {
        topmost: true,
        ..info(rect(1400, 700, 1900, 1000), false, true)
    };
    assert!(!classify(&pip, MONITOR, BAND).fullscreen);
    // Una ventana topmost que llena el monitor sí cuenta como pantalla completa.
    let pinned_full = WindowInfo {
        topmost: true,
        ..info(rect(0, 0, 1920, 1080), false, false)
    };
    assert!(classify(&pinned_full, MONITOR, BAND).fullscreen);
}

#[test]
fn ventana_ancha_pegada_arriba_tapa_la_isla() {
    let wide = info(rect(100, 0, 1800, 900), false, false);
    assert_eq!(
        classify(&wide, MONITOR, BAND),
        ForegroundState {
            fullscreen: false,
            covered: true
        }
    );
    // Una ventana estrecha que toca el borde superior no reduce la isla.
    let narrow = info(rect(760, 0, 1160, 900), false, false);
    assert_eq!(classify(&narrow, MONITOR, BAND), ForegroundState::default());
    // Una ventana ajustada a la mitad o abajo no molesta.
    let half = info(rect(960, 0, 1920, 1080), false, false);
    assert_eq!(classify(&half, MONITOR, BAND), ForegroundState::default());
    let bottom = info(rect(100, 300, 1800, 1080), false, false);
    assert_eq!(classify(&bottom, MONITOR, BAND), ForegroundState::default());
}

#[test]
fn el_escritorio_y_el_shell_no_cuentan() {
    let desktop = WindowInfo {
        shell: true,
        ..info(rect(0, 0, 1920, 1080), false, false)
    };
    assert_eq!(
        classify(&desktop, MONITOR, BAND),
        ForegroundState::default()
    );
}

#[test]
fn los_movimientos_se_miran_como_mucho_diez_veces_por_segundo() {
    let looks = (1000..2000).scan(0, |last, now| {
        let look = look_at_move(*last, now);
        if look {
            *last = now;
        }
        Some(look)
    });
    assert_eq!(looks.filter(|look| *look).count(), 10);
}

#[test]
fn maximizada_con_marco_no_es_pantalla_completa() {
    let maximized = info(rect(-8, -8, 1928, 1088), true, true);
    let state = classify(&maximized, MONITOR, BAND);
    assert!(!state.fullscreen);
    assert!(state.covered);
}

#[test]
fn maximizada_de_otro_monitor_no_reduce_la_isla() {
    let left = info(rect(-1928, -8, -8, 1088), true, true);
    assert_eq!(classify(&left, MONITOR, BAND), ForegroundState::default());
    let right = info(rect(1928, -8, 3848, 1088), true, true);
    assert_eq!(classify(&right, MONITOR, BAND), ForegroundState::default());
    let above = info(rect(0, -1088, 1920, -8), true, true);
    assert_eq!(classify(&above, MONITOR, BAND), ForegroundState::default());
    let below = info(rect(0, 1080, 1920, 2160), true, true);
    assert_eq!(classify(&below, MONITOR, BAND), ForegroundState::default());
}

#[test]
fn ancha_pegada_arriba_con_marco_reduce_sin_ocultar() {
    let wide = info(rect(100, 0, 1800, 900), false, true);
    assert_eq!(
        classify(&wide, MONITOR, BAND),
        ForegroundState {
            fullscreen: false,
            covered: true
        }
    );
}

#[test]
fn ventana_normal_pegada_arriba_no_tapa_la_isla() {
    // Más estrecha de tres cuartos del monitor.
    let narrow = info(rect(500, 0, 1400, 800), false, true);
    assert_eq!(classify(&narrow, MONITOR, BAND), ForegroundState::default());
    // Ancha pero separada del borde superior.
    let lowered = info(rect(100, 40, 1800, 900), false, true);
    assert_eq!(
        classify(&lowered, MONITOR, BAND),
        ForegroundState::default()
    );
    // Ancha pegada arriba pero fuera de la franja central.
    let side = info(rect(1920, 0, 3840, 900), false, true);
    assert_eq!(classify(&side, MONITOR, BAND), ForegroundState::default());
}

#[test]
fn ventanas_flotantes_no_tapan_la_isla_aunque_estan_maximizadas() {
    let topmost = WindowInfo {
        topmost: true,
        ..info(rect(-8, -8, 1928, 1088), true, true)
    };
    assert_eq!(
        classify(&topmost, MONITOR, BAND),
        ForegroundState::default()
    );
    let tool = WindowInfo {
        tool: true,
        ..info(rect(-8, -8, 1928, 1088), true, true)
    };
    assert_eq!(classify(&tool, MONITOR, BAND), ForegroundState::default());
}

#[test]
fn maximizada_sin_marco_que_no_llena_no_se_oculta() {
    let partial = info(rect(100, 0, 900, 700), true, false);
    assert_eq!(
        classify(&partial, MONITOR, BAND),
        ForegroundState::default()
    );
}
