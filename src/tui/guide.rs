//! Short guides for situations that involve more than one action.
//! Individual commands and effects live in the shared menu catalogue.
pub(super) struct Topic {
    pub name: &'static str,
    pub steps: &'static [&'static str],
}

pub(super) const TOPICS: &[Topic] = &[
    Topic {
        name: "Primeros pasos",
        steps: &[
            "Pulsa P y confirma con s. Elige Planear con IA o Practicar sin IA.",
            "Cuenta tu idea. Pide «Guarda el plan» y sal de la IA. Revisa el plan antes de aplicarlo.",
            "Para varias IA pulsa A. Configura tus cuentas, guarda la base, prepara borradores y aprueba el lote.",
            "En Trabajar en una tarea define sus requisitos. Usa Revisar especificación y después vuelve a la tarea para programar.",
            "Elige Verificar resultado para probar. Tab abre las categorías, Esc vuelve y q sale.",
        ],
    },
    Topic {
        name: "Encontrar una acción",
        steps: &[
            "Pulsa Tab para recorrer las categorías. Usa ↑↓ para elegir y pulsa Intro para ver sus acciones.",
            "También puedes pulsar Ctrl+K y escribir palabras como cuotas, proyecto o pruebas. La búsqueda incluye las instrucciones.",
            "Lee qué hace la acción, qué puede cambiar y qué hacer después. Usa Av Pág para leer el resto.",
            "Intro abre la opción. Si pide confirmación, usa s para aceptar o Esc para cancelar.",
        ],
    },
    Topic {
        name: "Trabajar en una tarea",
        steps: &[
            "Pulsa Espacio y elige una tarea con ↑↓. Comprueba la descripción y sus dependencias.",
            "Pulsa b y confirma para preparar un encargo. Revisa los requisitos antes de compartirlos con un agente.",
            "Pulsa R para preparar un relevo si necesitas otro agente. Tú decides si compartes la propuesta.",
            "Usa r para actualizar el tablero y v para revisar los cambios de Git en modo en vivo.",
        ],
    },
    Topic {
        name: "Leer datos en vivo",
        steps: &[
            "Al abrir un proyecto en modo local, el panel lee el tablero desde los archivos.",
            "Para consultar agentes y cuotas pulsa l (letra ele). Confirma con s solo si confías en los scripts del proyecto.",
            "Cada consulta puede ejecutar código de la carpeta. Revisa tus permisos y conexiones antes de activarla.",
            "Usa h para ver agentes, p para revisar el reparto y a para consultar cuotas. Pulsa l de nuevo para parar.",
        ],
    },
    Topic {
        name: "Resolver avisos",
        steps: &[
            "Pulsa i para ver avisos de todos los proyectos. Elige uno y pulsa Intro para ir a su origen.",
            "Corrige la causa en el proyecto. Desde Avisos pulsa r para actualizar todos los tableros.",
            "Usa x para ocultar el aviso durante esta sesión. La tarea permanece igual.",
            "Cambia de proyecto con n. La barra marca avisos con !, actividad con ▶, pausas largas con ~ y entregas recientes con ✓.",
        ],
    },
    Topic {
        name: "Abrir una terminal",
        steps: &[
            "Pulsa t y luego +. Da un nombre a la terminal, por ejemplo pruebas. Pulsa Intro y confirma con s.",
            "Selecciona su nombre, pulsa Intro y confirma para escribir en ella.",
            "Ctrl+] vuelve al panel y deja la terminal activa. Escribe exit dentro de la terminal para salir de la consola.",
            "Para detener una terminal desde el panel, selecciónala, pulsa x y revisa la confirmación. Se interrumpirá su trabajo.",
        ],
    },
    Topic {
        name: "Agentes y consumo",
        steps: &[
            "Con e puedes elegir un cliente para una función. Escribe implement codex para programar con Codex o review auto para dejar la revisión en automático.",
            "Con G fija una meta. Escribe 5 200000 para cinco tareas y 200 000 tokens. Escribe borrar para retirarla.",
            "Consulta el progreso con u. Una meta es un aviso y no limita los cobros. Revisa tus cuotas antes de usar un servicio externo.",
        ],
    },
    Topic {
        name: "Comprobar cambios",
        steps: &[
            "En modo en vivo, pulsa f para comparar el proyecto con la auditoría anterior. La primera crea una referencia local.",
            "Abre Tab y elige Pruebas. Lee las instrucciones del proyecto antes de confirmar la ejecución.",
            "Si ejecutas el modo noche, pulsa y para consultar el historial. Un código de salida 0 indica éxito.",
        ],
    },
    Topic {
        name: "Controles y aspecto",
        steps: &[
            "Haz clic en una pestaña o categoría. Un clic en una fila la selecciona. Otro clic en la fila seleccionada la abre.",
            "Usa la rueda sobre la lista para cambiar de fila y sobre el detalle para leer. El teclado admite j/k, Inicio, Fin y Re/Av Pág.",
            "Arrastra el divisor o usa [ y ] para ajustar el tamaño. Pulsa m para cambiar el tema.",
            "Con varios proyectos, pulsa o para ordenarlos o z para ocultar la barra lateral. Estas preferencias se guardan en tu equipo.",
        ],
    },
];
