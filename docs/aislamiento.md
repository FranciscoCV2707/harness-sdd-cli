# Qué ocurre cuando varias IA trabajan a la vez

Imagina dos tareas independientes. Una cambia `app/buscar.py` y otra cambia `app/exportar.py`. Si hay dos cuentas con cuota suficiente y el equipo tiene capacidad, ambas pueden empezar a la vez. Si las dos necesitan modificar `app/main.py`, se turnan para evitar que una borre cambios de la otra.

## Antes de empezar

Trabaja en una rama local de prueba dentro de un proyecto de confianza. Abre la raíz del repositorio, revisa `git status` y guarda el punto de partida con `harness auto checkpoint`. Incluye las fuentes, las pruebas y su configuración. Una copia de Git parte de lo guardado en un commit. Las dependencias o recursos ignorados de la carpeta original pueden faltar en ella.

Revisa [cómo aprobar el lote](aprobacion.md) y usa `harness auto plan` para saber qué puede avanzar. Mientras se ejecuta `harness auto run`, consulta `harness auto watch` en otra terminal. Evita editar la rama o cambiar de rama durante la ronda.

## Qué llega a tu rama

1. Cada cliente recibe una carpeta Git independiente, con su propia copia de los archivos y sin una rama activa. Sus commits personales no pasan a tu historial.
2. El coordinador compara los archivos finales con el punto de partida. Comprueba las rutas autorizadas y vuelve a calcular el cambio tras la revisión. Si alguien cambia la propuesta durante la revisión, se detiene la integración.
3. Para integrar la primera tarea, aplica solo el cambio revisado en otra carpeta temporal. Ejecuta `harness supervise verify --timeout 1200` ahí. Los borradores solo pasan controles de alcance y contenido, sin ejecutar la aplicación.
4. Si las pruebas pasan y tu rama sigue limpia en el mismo commit, Git avanza la rama. La segunda tarea se prueba de nuevo sobre la versión que ya contiene la primera. Si falla, la primera sigue integrada.
5. El cierre es un paso separado. Solo puede pasar la tarea elegida de `spec_ready` a `done` y sustituir la referencia `HEAD` al final de las filas de trazabilidad por el identificador del commit integrado. En SDD también sincroniza el contador de `STATUS.md`. Si falta evidencia, puedes tener código integrado y una tarea abierta.

Los commits automáticos son locales y se crean con la identidad `Harness SDD`. Las operaciones internas de integración omiten los hooks de Git. El coordinador no hace `push`. Comprueba el resultado con `git log -5 --oneline` y `git show --stat` antes de publicar.

## Pruebas independientes de Roblox

Cada módulo `tests/luau/<tarea>.luau` devuelve una tabla con funciones sin argumentos `R1`, `R2` y las demás pruebas Luau de esa tarea. Cada función usa `assert` con un mensaje para comprobar el resultado y devuelve `true` solo si pasa. El coordinador añade las llamadas y las líneas del informe TAP al integrar, sobre el último commit probado. Si el identificador de la tarea es `run`, se reserva el nombre `auto-run.luau` para evitar confundirlo con el ejecutor.

Se conserva el ejecutor original y se comprueba su plan TAP final. Si lo has personalizado y ya no termina con una línea como `print("1..1")`, revisa la integración manualmente o incluye expresamente `tests/luau/run.luau` en el plan. En ese caso el agente debe modificar el ejecutor y las tareas que lo compartan irán por turnos.

## Qué puede bloquear una integración

| Aviso | Qué revisar |
| --- | --- |
| Cambios locales o rama distinta | Detén la ronda y revisa `git status`. Conserva tus ediciones antes de retomar el trabajo. |
| Fuera de alcance | Especifica cada ruta relativa con `/`, incluidas las pruebas. No uses comodines. Revisa el plan y vuelve a aprobar si cambia el alcance. |
| Archivo protegido | El tablero, las aprobaciones, la configuración del harness y las instrucciones de los clientes requieren revisión humana. En Roblox, Harness registra los identificadores Luau de esa tarea en `rbx.json` y conecta los casos de `tests/luau/<tarea>.luau` al ejecutor de pruebas. La autorización muestra esos cambios. |
| Archivo no válido | La automatización admite hasta 256 rutas, texto UTF-8 y 4 MiB por propuesta. Revisa manualmente eliminaciones, enlaces, ejecutables, binarios y posibles secretos. |
| Sin pruebas en SDD | Define una suite real en `TEST_CMD` dentro de `init.config.sh` y comprueba que el harness confirma su ejecución. |
| Verificación de Roblox incompleta | Prepara las herramientas del juego y ejecuta la verificación local. Se exige un informe nuevo en `build/tests.tap` con todos los casos registrados. Los criterios manuales requieren Roblox Studio. |

## Si se interrumpe un encargo

Consulta `harness auto status` y después `harness auto recover nombre-de-la-tarea`. Revisa la carpeta indicada, el historial y la cuota utilizada. Puedes inspeccionar una copia desde otra terminal con `git -C "ruta-de-la-copia" status` y `git -C "ruta-de-la-copia" diff HEAD`. El segundo comando no incluye los archivos nuevos sin registrar. Conserva los cambios que necesites antes de liberar la reserva con `harness auto recover nombre-de-la-tarea --reviewed`. Una copia con archivos nuevos, incluso ignorados, o con un commit propio no se considera vacía para reasignarla.

**Una copia Git separa los archivos de trabajo, pero comparte el repositorio y los permisos de tu usuario.** Los clientes y las pruebas ejecutan código local. Usa únicamente proyectos, clientes y comandos de confianza. Mantén los secretos fuera del repositorio. El detector de patrones puede generar falsos positivos y pasar por alto datos sensibles.
