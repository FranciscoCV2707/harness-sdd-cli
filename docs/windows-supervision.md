# Supervisión en Windows

Usa PowerShell o Terminal de Windows en la carpeta de tu proyecto. La CLI ejecuta Python de Windows y usa Git Bash para la parte de SDD escrita en Bash. No busca el `bash.exe` de WSL. Estas funciones no necesitan iniciar sesión en una IA.

## Empezar con el límite adecuado

1. Ejecuta `harness deps --install` y revisa las descargas. En Roblox añade `--tools` para preparar también Rojo y las herramientas del juego.
2. Revisa la carpeta y sus comandos antes de ejecutarlos. En SDD comprueba que `TEST_CMD` y los demás pasos de `init.config.sh` funcionen en Windows. Una comprobación sin pruebas configuradas no verifica el programa.
3. Elige una orden según el objetivo. Cada ejemplo usa el proyecto abierto.

| Objetivo | Orden |
| --- | --- |
| Probar una vez durante un máximo de 15 minutos | `harness supervise check --timeout 900` |
| Repetir la verificación completa con un máximo de 4 GiB de memoria comprometida y 20 minutos de CPU acumulada | `harness supervise verify --memory-mib 4096 --cpu-seconds 1200` |
| Vigilar los cambios hasta 60 lecturas, separadas al menos 60 segundos | `harness supervise watch --cycles 60 --interval 60 --timeout 4000` |
| Generar un juego sin publicarlo | `harness supervise build --timeout 600 --disk-mib 2048` |
| Ejecutar una prueba propia de una aplicación SDD | `harness run -- python3 -m unittest discover -s app` |
| Consultar el hardware y la admisión de tareas | `harness resources` |

El modo de vigilancia conserva los controles de `night --audit --check`. Evalúa los cambios antes de repetir pruebas. No solicita propuestas a agentes. Para sesiones largas, abre primero una consola local con `harness terminal start pruebas`, entra con `harness terminal attach pruebas` y ejecuta ahí la orden. Usa **Ctrl+]** para separar la consola. Apagar el equipo termina los procesos.

## Qué pasa al alcanzar un límite

En Windows, el supervisor crea el proceso suspendido, lo asigna a un objeto de trabajo de Windows (Job Object) y solo entonces lo reanuda. Al cerrar el supervisor, el sistema retira los procesos que siguen dentro de ese trabajo. El resto de las aplicaciones queda fuera del grupo. El aislamiento de procesos no es una caja de seguridad para ejecutar código desconocido.

- El tiempo total cuenta el tiempo transcurrido, incluidas las esperas. Al vencer `--timeout` la CLI devuelve 124. El tiempo de CPU del grupo mide el trabajo acumulado y puede avanzar más rápido cuando intervienen varios núcleos.
- Si el proyecto o los temporales tienen menos espacio libre que `--disk-mib`, se detiene con 75. Los límites de memoria y CPU configurados en el Job Object los aplica Windows. Un programa que se queda sin memoria puede devolver su propio error.
- En la plantilla SDD se mantiene una sola reserva de compilación por cuenta y un trabajo por paso. Los bloqueos se liberan al terminar el proceso que sostiene la reserva. Si ya hay una comprobación activa, espera a que termine antes de reintentar.
- `HARNESS_RESOURCE_LOAD_PERCENT` entre 1 y 100 compara la **ocupación de CPU muestreada por Windows** durante la admisión del paso. No equivale a la carga media POSIX del último minuto. Cero desactiva ese umbral. Los límites de RAM y disco del proyecto siguen vigentes.

## Monitor de Actions para SDD

Con el repositorio apuntando a GitHub en `origin`, prepara el cliente `gh` e inicia sesión. La comprobación `gh auth status` debe indicar que tiene acceso al repositorio. Después puedes utilizar estas órdenes.

```powershell
harness monitor --fetch
harness monitor --fetch --workflow ci.yml --watch 120
```

La primera consulta la integración continua del commit de `origin/main`. La segunda repite la consulta cada dos minutos. Sustituye `ci.yml` por tu archivo de flujo de trabajo. Sin `--fetch` se usa la referencia remota que ya conoce tu copia. La cola se guarda en el directorio Git común, bajo `harness-monitor/<commit>`. El informe queda en `review.md` y los detalles en `event.json` cuando la CI ha finalizado. El monitor verifica el commit y usa un bloqueo local. No autoriza reparaciones automáticas, publicación ni envíos de código a modelos.

## Salidas y compilaciones de SDD

1. Ejecuta `harness artifacts` para revisar los archivos registrados por el coordinador. El plazo mínimo predeterminado es de 168 horas desde el cierre.
2. Usa `harness artifacts --builds` para revisar por separado las compilaciones que el adaptador declaró desechables al crearlas y selló al terminar.
3. Añade `--apply` únicamente cuando quieras eliminar los candidatos comprobados. `--older-hours` y `--min-kib` permiten limitar la selección. En Windows los tamaños son bytes lógicos. No indican los bytes físicos que liberará una unidad comprimida.

La revisión conserva las ejecuciones activas y las salidas alteradas o sin registrar. Comprueba el dueño, la ruta, la identidad de los archivos y su contenido. Rechaza enlaces, puntos de reanálisis y archivos en uso. Para retirar salidas utiliza identificadores abiertos de Windows. No vacía la carpeta de forma recursiva. Si hay un aviso de conservación, cierra las herramientas que usan esos archivos y revisa el motivo antes de volver a intentarlo.

## Suscripciones y límites de compatibilidad

La declaración de cuota de SDD queda en el perfil del usuario, bajo `.local\state\harness\subscriptions`. La CLI comprueba el propietario y la lista de permisos privada de Windows. No valida el saldo del proveedor por ti. Declara solo el tiempo cubierto por una suscripción vigente y evita las recargas automáticas. Una declaración agotada o caducada no permite iniciar un agente.

Usa las órdenes de la CLI. Ejecutar los scripts de la plantilla directamente desde otra consola no activa su puente de Windows. La compatibilidad está vinculada a la revisión de SDD indicada en el README. Herramientas o comandos de tu aplicación que requieran exclusivamente Linux, permisos no disponibles, clientes externos, sesiones reales y pruebas visuales de Studio dependen del entorno. Las pruebas automatizadas usan una cola de CI simulada y cuentas temporales locales. No realizan compras ni consumen tokens.
