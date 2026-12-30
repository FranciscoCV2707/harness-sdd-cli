# De una idea a la primera tarea

Abre PowerShell en la carpeta donde quieres crear el proyecto y escribe `harness start`. Si estás dentro de un proyecto de Harness, se abrirá el asistente para retomarlo. Usa ↑ y ↓ para elegir, Intro para abrir y Esc para volver. En las preguntas `[s/N]`, Intro conserva la opción «no».

## 1. Elige cómo vas a trabajar

Elige **un solo cliente** entre Codex, Claude Code, Antigravity CLI y OpenCode Go. Si falta su programa oficial, el asistente muestra el enlace oficial y en Windows x64 ofrece instalar el cliente con WinGet cuando esté disponible. Inicia sesión en ese cliente y revisa que tu modelo esté incluido en el plan, tengas cuota y hayas desactivado el gasto adicional. Harness no compra créditos ni puede imponer límites de facturación a un proveedor.

¿Solo quieres aprender el recorrido? Elige **Seguir sin IA** y acepta crear una propuesta de ejemplo. Podrás practicar la revisión sin abrir una cuenta ni consumir cuota.

Elige una plantilla, indica una carpeta nueva y revisa las herramientas sugeridas. Si todavía estás decidiendo el lenguaje, puedes volver después a **Preparar herramientas**.

## 2. Cuéntale tu idea a la IA

El asistente abre el cliente elegido en la misma terminal. Prueba a decirle algo como esto.

> Quiero una aplicación en Python para recordar mis pendientes. Solo la usaré en mi PC. Pregúntame qué necesito antes de programar. Propón tres tareas pequeñas y dime cómo comprobaríamos cada una.

Para Roblox puedes empezar con otra idea.

> Quiero un juego de cosecha para dos personas, con partidas de cinco minutos y sin compras. Ayúdame a elegir las reglas y dime qué probaríamos en Roblox Studio.

Cuando estés conforme, di **«Guarda el plan»**. Espera a que el cliente confirme que escribió `PLAN.harness.json` y sal de ese cliente para volver a Harness. Si ya tienes un proyecto, entra a **Planear con IA** desde el asistente.

La conversación empieza en una carpeta temporal. Harness recoge la propuesta y pide permiso antes de compartir un plan previo. Esta carpeta separa los archivos de trabajo, aunque el cliente sigue teniendo los permisos de tu usuario. Evita incluir contraseñas, claves o datos privados.

## 3. Lee el plan y decide qué entra al tablero

En **Revisar y aplicar plan** comprueba para qué sirve cada tarea, de qué otras depende y cómo se probará. Si algo no te convence, cancela y usa **Planear con IA** para corregir la propuesta. También puedes editar `PLAN.harness.json` tú mismo.

| Al aplicar | Qué queda en el proyecto |
| --- | --- |
| Aplicación SDD | Las tareas nuevas aparecen como `pending` en `feature_list.json`. Los criterios y las pruebas propuestas sirven para preparar la especificación. |
| Roblox | El generador del juego aplica `game.plan.json`, prepara documentos y crea cuatro borradores por tarea en `specs/`. Revisa el diseño y responde por separado si deseas aprobarlo. |

Una tarea `pending` aún necesita tu revisión. Aplicar el plan no inicia una implementación, ejecuta pruebas ni aprueba los requisitos.

## 4. Define y revisa una tarea

Elige **Trabajar en una tarea → Definir**. Ahora el cliente se abre en el **proyecto real** y puede modificar sus archivos. Pídele que siga `AGENTS.md` y prepare una propuesta, sin marcar aprobaciones ni programar.

En aplicaciones SDD hay tres decisiones previas. Pídele que las prepare contigo en orden. Lee cada documento, decide el valor de `status` en su encabezado y completa personalmente su casilla de aprobación con la fecha real. Ante una duda, conserva el borrador y pide cambios.

| Documento | Decisión que tomas |
| --- | --- |
| `docs/product.md` | ¿A quién ayuda y qué hace? Usa `approved` si lo aceptas o `skipped` si decides omitir la definición. |
| `docs/stack.md` | ¿Qué tecnología usarás? Usa `approved` para la propuesta aceptada, `kept` para conservar la actual o `migrating` en una migración acordada. |
| `docs/visual-direction.md` | ¿Qué aspecto tendrá? Elige `approved`, `skipped` o `not-applicable` si no hay interfaz. Explica el motivo cuando corresponda. |

En Roblox, primero aprueba el diseño si estás conforme. Revisa después los borradores de cada tarea y conserva los identificadores de las pruebas.

Vuelve al asistente y elige **Revisar especificación**. Introduce el número de la tarea. Lee los cuatro documentos de `specs/<tarea>/`.

- `requirements.md` detalla el comportamiento que esperas.
- `design.md` describe cómo se va a resolver.
- `tasks.md` propone los pasos y las pruebas.
- `traceability.md` relaciona cada requisito con la prueba que lo demostrará.

Solo si estás de acuerdo, edita personalmente `requirements.md`. En Windows se ofrece abrir el Bloc de notas. Cambia el encabezado a `status: approved` y completa la línea `- [x] Aprobado por humano (fecha: AAAA-MM-DD)` con la fecha real. Guarda en UTF-8. Si el proyecto SDD tiene `APPROVERS`, un responsable permitido debe registrar su aprobación en un commit firmado.

Revisa de nuevo el contenido. Si confías en la carpeta, escribe la frase solicitada, por ejemplo `HABILITAR crear-tarea`. Intro cancela. Harness comprueba dependencias y ejecuta los controles de la plantilla. Si pasan, cambia únicamente esa tarea a `spec_ready`. La CLI nunca rellena tu casilla.

## 5. Programa, prueba y retoma

En **Trabajar en una tarea → Programar**, pídele al cliente que implemente únicamente la tarea autorizada y muestre las pruebas. Al volver, usa **Verificar resultado**. Lee también lo que falta por comprobar en el entorno real, por ejemplo una partida con dos clientes en Studio. El cierre de una conversación no marca la tarea como terminada.

Puedes cerrar Harness y volver con `harness start` en la carpeta del proyecto o pulsar **P** en su tablero. Tu plan y tus tareas siguen en disco. Las conversaciones pertenecen a cada cliente.

## Referencia para trabajar sin menús

| Comando en la carpeta del proyecto | Para qué sirve |
| --- | --- |
| `harness ai` | Revisar el cliente oficial y su acceso. |
| `harness roadmap --example` | Mostrar el formato de la plantilla actual, sin escribir archivos. |
| `harness roadmap` | Leer la propuesta y mostrar los cambios, sin ejecutar scripts del proyecto. |
| `harness roadmap --apply` | Pedir confirmación y aplicar las tareas. Se puede repetir sin duplicarlas. |
| `harness plan` | En Roblox, consultar el estado y la huella del diseño nativo. |
| `harness roadmap --approve HUELLA` | Solo en Roblox, registrar personalmente la aprobación del diseño aplicado. Usa la huella exacta mostrada. |
| `harness board` | Consultar las tareas y sus estados. |
| `harness review` | Revisar y habilitar una especificación desde una terminal interactiva. Sin terminal solo informa. |

`harness roadmap --json` ofrece la vista previa en JSON. Para automatizar la importación local de una propuesta ya revisada existe `--apply --yes --json`. En Roblox ejecuta código del proyecto, así que úsalo solo en carpetas de confianza. Esa opción no aprueba el diseño ni autoriza una tarea.

La orden `harness review --check TAREA` vuelve a validar una tarea ya habilitada en una carpeta de confianza. Ejecuta los controles del proyecto sin abrir una IA.

### Si escribes el plan a mano

Guarda `PLAN.harness.json` en la raíz, en UTF-8, sin bloques Markdown. Este ejemplo es para una aplicación SDD.

```json
{
  "schema": 1,
  "name": "Mis pendientes",
  "features": [
    {
      "slug": "crear-tarea",
      "goal": "Añadir una tarea con un título desde el teclado.",
      "files": ["app/main.py", "app/test_main.py"],
      "depends_on": [],
      "criteria": [
        {
          "accept": "Un título vacío deja la lista sin cambios.",
          "test": "Enviar espacios y comprobar que el contador sigue en cero."
        }
      ]
    }
  ]
}
```

Incluye de 1 a 500 tareas. Usa identificadores únicos de 2 a 51 caracteres con letra inicial, minúsculas inglesas, dígitos y guiones. El objetivo, cada criterio y cada prueba deben tener entre 12 y 500 caracteres. Usa rutas relativas con `/` y evita dependencias circulares. Una segunda tarea podría declarar `"depends_on": ["crear-tarea"]`.

En Roblox parte del ejemplo de `harness roadmap --example` del propio juego. Incluye las decisiones del diseño, un límite numérico de rendimiento y el campo `mode` con `studio` o `luau` en cada prueba. Usa archivos de `src/`, `tests/`, `assets/`, `docs/` o `maps/`.

### Si algo se detiene

- **No aparece el plan.** Vuelve a la conversación de planificación y comprueba que se haya guardado `PLAN.harness.json` antes de salir.
- **Ya existe la tarea.** Si se aplicó sin cambios, puedes continuar. Si cambió el objetivo, conserva la tarea original y añade una nueva con otro identificador.
- **Roblox ya tiene un diseño aprobado.** La importación protege las decisiones anteriores. Revisa el cambio con `harness python harness.py plan diff PLAN.harness.json` y sigue `docs/gameplan.md` del juego.
- **Falta una especificación.** Vuelve a **Definir**, completa los documentos y repite la revisión. Si falla un control, el tablero conserva la tarea pendiente.
