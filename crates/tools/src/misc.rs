//! Otras utilidades: generador de nombres aleatorios en español.

use std::sync::OnceLock;

use dux_contracts::result::{CodeView, ResultView};
use dux_contracts::tool::{
    Category, FieldKind, RunMode, Tool, ToolDescriptor, ToolError, ToolField, ToolInput,
    ToolOutput, ToolRunContext,
};
use dux_core::i18n::t;

use crate::rng::Rng;

const CATEGORIES: &[Category] = &[Category::Misc];

const FIRST_NAMES: &[&str] = &[
    "Alejandro",
    "Lucía",
    "Carlos",
    "María",
    "Javier",
    "Sofía",
    "Daniel",
    "Elena",
    "Pablo",
    "Carmen",
    "Diego",
    "Laura",
    "Andrés",
    "Marta",
    "Sergio",
    "Paula",
    "Álvaro",
    "Clara",
    "Iván",
    "Nuria",
    "Adrián",
    "Irene",
    "Rubén",
    "Alba",
    "Hugo",
    "Sara",
    "Martín",
    "Cristina",
    "Óscar",
    "Eva",
    "Raúl",
    "Rocío",
    "Fernando",
    "Patricia",
    "Guillermo",
    "Andrea",
    "Jorge",
    "Beatriz",
    "Miguel",
    "Silvia",
];

const SURNAMES: &[&str] = &[
    "García",
    "Rodríguez",
    "González",
    "Fernández",
    "López",
    "Martínez",
    "Sánchez",
    "Pérez",
    "Gómez",
    "Martín",
    "Jiménez",
    "Ruiz",
    "Hernández",
    "Díaz",
    "Moreno",
    "Muñoz",
    "Álvarez",
    "Romero",
    "Alonso",
    "Gutiérrez",
    "Navarro",
    "Torres",
    "Domínguez",
    "Vázquez",
    "Ramos",
    "Gil",
    "Ramírez",
    "Serrano",
    "Blanco",
    "Molina",
    "Morales",
    "Suárez",
    "Ortega",
    "Delgado",
    "Castro",
    "Ortiz",
    "Rubio",
    "Marín",
    "Sanz",
    "Iglesias",
];

/// Nombre completo con nombre de pila y dos apellidos distintos.
fn random_full_name(rng: &mut Rng) -> String {
    let first = FIRST_NAMES[rng.below(FIRST_NAMES.len())];
    let first_surname = rng.below(SURNAMES.len());
    let mut second_surname = rng.below(SURNAMES.len());
    if second_surname == first_surname {
        second_surname = (second_surname + 1) % SURNAMES.len();
    }
    format!(
        "{first} {} {}",
        SURNAMES[first_surname], SURNAMES[second_surname]
    )
}

pub fn tools() -> Vec<Box<dyn Tool>> {
    vec![Box::new(RandomNames)]
}

struct RandomNames;

impl Tool for RandomNames {
    fn descriptor(&self) -> ToolDescriptor {
        static FIELDS: OnceLock<Vec<ToolField>> = OnceLock::new();
        ToolDescriptor {
            id: "misc.random_names",
            name_key: "tools.misc.random_names.title",
            description_key: "tools.misc.random_names.description",
            categories: CATEGORIES,
            fields: FIELDS.get_or_init(|| {
                vec![
                    ToolField::new(
                        "count",
                        FieldKind::Integer,
                        "tools.misc.random_names.field.count",
                    )
                    .default_value("10")
                    .hint("tools.misc.random_names.field.count.hint"),
                ]
            }),
            custom_view: false,
            run_mode: RunMode::Live,
        }
    }

    fn run(&self, input: &ToolInput, _ctx: &dyn ToolRunContext) -> Result<ToolOutput, ToolError> {
        let count = if input.text("count").trim().is_empty() {
            10
        } else {
            input.integer("count")?
        };
        if !(1..=500).contains(&count) {
            return Err(ToolError::invalid("la cantidad debe estar entre 1 y 500"));
        }
        let mut rng = Rng::seeded();
        let names: Vec<String> = (0..count).map(|_| random_full_name(&mut rng)).collect();
        let text = names.join("\n");
        // Cabecera con el total generado; el cuerpo sale numerado por la vista de código.
        let title = format!("{} · {count}", t("tools.misc.random_names.title"));
        let view = ResultView::Code(CodeView {
            title: Some(title),
            source: text.clone(),
        });
        Ok(ToolOutput::text(&text).with_view(view))
    }
}

#[cfg(test)]
#[path = "../tests/unit/misc_tests.rs"]
mod tests;
