# Autorizar el trabajo de varias IA

Imagina dos tareas, `crear-tarea` y `buscar`. La segunda necesita la primera. Puedes revisar las dos de una vez. El equipo empezará por crear y pondrá en marcha la búsqueda cuando la primera esté terminada. Otras tareas independientes con archivos distintos podrán avanzar en paralelo, si hay cuota y capacidad disponibles.

## Antes de delegar

1. Entra en la carpeta del proyecto. Revisa la propuesta con `harness roadmap` y aplica lo que aceptes con `harness roadmap --apply`.
2. En SDD, completa y aprueba personalmente las decisiones de producto, tecnología y diseño visual en `docs/product.md`, `docs/stack.md` y `docs/visual-direction.md`. En Roblox, revisa el diseño del juego y ejecuta el comando con la huella que imprime `harness roadmap`.
3. Revisa los clientes y su facturación con `harness ai`, `harness auto setup` y `harness auto quota`. Desactiva las recargas y gastos adicionales con cada proveedor. Los encargos de borrador, implementación y revisión pueden consumir cuota incluida.
4. Guarda una base local con `harness auto checkpoint`. Si faltan especificaciones, consulta `harness auto plan --draft` y usa `harness auto draft` para pedirlas. También puedes redactarlas tú.

Cada tarea requiere cuatro archivos en `specs/<nombre>/`. En `requirements.md` revisa qué debe conseguir y cómo se acepta. En `design.md` revisa la solución. En `tasks.md` consulta los pasos. En `traceability.md` comprueba cómo se demostrará cada requisito.

Si prefieres usar un menú, abre `harness auto`. El panel te guía para configurar las cuentas, registrar las decisiones de la plantilla y guardar una base local. En SDD, cada decisión indica los valores aceptados de `status`. Para un proyecto sin interfaz puedes usar `not-applicable` en el documento visual y explicar el motivo. Completa personalmente la casilla de aprobación y su fecha.

## Qué guarda el punto de partida

`harness auto checkpoint` muestra la lista de archivos nuevos y modificados. Revísala antes de aceptar. En un proyecto nuevo prepara Git si hace falta, guarda el primer commit local y crea la rama `prueba/harness-auto` para el equipo. Si ya hay historial en `main` o `master`, crea la rama de prueba antes de guardar. Si estás en otra rama continúa allí. No añade remotos ni publica. En SDD el contador de `STATUS.md` se sincroniza con el tablero al aplicar, aprobar o cerrar tareas.

- **Git pide una identidad**. Configura tu nombre y tu correo en esa carpeta con `git config user.name "Tu nombre"` y `git config user.email "tu-correo"`. Vuelve a intentar el guardado. Se respetan los controles de Git y tu configuración de firma.
- **Hay cambios preparados o conflictos**. Consulta `git status`. El comando conserva tu selección. Resuelve esos cambios en Git antes de guardar otro punto.
- **Hay archivos privados o generados**. Comprueba el contenido y excluye las rutas locales con `.gitignore`. La detección de claves es preventiva y puede pasar por alto información sensible. Revisa la lista completa. Guarda manualmente en Git cualquier binario nuevo que hayas verificado.
- **Ya existe la rama de prueba**. Revisa tus ramas con `git branch` y elige la de trabajo con `git switch` antes de repetir el comando.

## Una sola decisión para el lote

Ejecuta `harness auto approve` en una terminal interactiva para revisar todas las tareas pendientes y las que ya tengan especificaciones listas. Para limitar el permiso, indica sus nombres del tablero.

```sh
harness auto approve crear-tarea buscar
```

Lee las especificaciones, dependencias y archivos de cada encargo. **Intro cancela sin cambios**. Si estás de acuerdo con todo y confías en los scripts del proyecto, escribe la frase que aparece en pantalla con la huella de 12 caracteres y la fecha real en formato AAAA-MM-DD. Usa tu propia terminal. No entregues esta decisión a una IA. No existe un modo `--yes` para este paso.

La confirmación autoriza expresamente cada documento mostrado. En los requisitos pendientes cambia el estado de `draft` a `approved` y marca la casilla humana con tu fecha y la huella del lote. Conserva las aprobaciones que ya estaban registradas. A continuación ejecuta los controles locales. Si el proyecto exige una firma de `APPROVERS`, las ediciones se conservan y el nuevo permiso queda pendiente. Revisa los cambios, registra personalmente los documentos con `git commit -S` desde tu rama de prueba y vuelve a ejecutar `harness auto approve`.

**Cada lote reemplaza el permiso anterior**. Si autorizas solo `buscar`, una tarea anterior que no incluyas queda fuera del permiso aunque siga figurando como `spec_ready`. El permiso local se guarda en `autonomy-approval.json` en el directorio de estado del proyecto, fuera de Git. Eliminar ese archivo mientras el equipo está detenido retira el permiso. Al cambiar de equipo o clonar el proyecto hay que revisar el lote de nuevo.

## Empezar y comprobar el avance

```sh
harness auto checkpoint
harness auto plan
harness auto run
```

Con `harness auto checkpoint` revisas los archivos antes de guardarlos en Git local. Con `harness auto plan` ves qué tareas pueden comenzar. Solo `harness auto run` inicia esta ronda de implementación. Puedes consultar el avance desde otra terminal con `harness auto watch`.

- **Sin permiso vigente**. Revisa los cambios y vuelve a autorizar. La huella comprueba el plan, las decisiones, las instrucciones principales, la configuración, los datos de la tarea, sus requisitos y su diseño. Permite actualizar el estado, los pasos realizados, la trazabilidad y el registro de pruebas de Roblox.
- **Faltan dependencias**. La tarea sigue autorizada. El coordinador la vuelve a evaluar cuando se cierran sus dependencias.
- **Falta evidencia**. El cierre requiere pruebas, revisión independiente y los controles de la plantilla. En la tabla de trazabilidad, una fila SDD puede ser `| R1 | app/test.py::test_valid | HEAD |`. Para Luau puede ser `| R1 | RBX-001-R1 | HEAD |`. El coordinador sustituye `HEAD` por el identificador real del commit integrado al cerrar la tarea.
- **Prueba en Roblox Studio**. Verifica personalmente el criterio manual según el plan del juego. El coordinador deja la tarea abierta y conserva el trabajo para revisión.
