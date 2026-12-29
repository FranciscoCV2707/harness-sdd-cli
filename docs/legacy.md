# Comandos opcionales de la versión 2

El [panel y los comandos nativos de la versión 3](../README.md) funcionan sin instalar estos programas. Esta guía se mantiene para quienes ya usan sus sesiones o exportaciones. El inicio normal no ejecuta ninguno de los dos.

## Herdr

Instala [Herdr 0.9.5](https://github.com/herdrdev/herdr/releases/tag/v0.9.5) en el entorno donde usas la CLI. Para observar una sesión existente, copia el nombre que devuelve `sessions`. En los ejemplos la sesión se llama `roblox`.

```sh
harness herdr sessions
harness herdr status --session roblox --json
harness tui --live --session roblox
harness herdr watch --session roblox --interval 60 --count 10
harness herdr focus w1:p1 --session roblox
```

En Linux, WSL2 y macOS, los eventos de agentes y paneles disparan una lectura nueva. La TUI agrupa ráfagas y mantiene una comprobación periódica. Tras una desconexión descarta datos obsoletos, vuelve a suscribirse y consulta el estado actual. Windows nativo y SSH usan consultas periódicas. `watch` emite JSON por línea, con `source` y, si falla la lectura, `stale: true`. Sin `--count` continúa hasta Ctrl+C.

`focus` vuelve a comprobar que el panel pertenece al proyecto. No escribe respuestas. El estado `done` de Herdr indica que el agente está disponible para otra entrada. La finalización de una tarea la determina el tablero. Reconectar el observador no restaura procesos perdidos en un reinicio.

Para una máquina ya configurada en Herdr usa el nombre del perfil SSH y la ruta absoluta del proyecto remoto. La sesión la elige el perfil. La ruta se utiliza para filtrar los agentes. Las tareas, las acciones y los informes de la TUI corresponden al proyecto local. No combines este modo con `--also`.

```sh
harness herdr status --machine taller --remote-root /srv/Faro --json
harness tui --live --machine taller --remote-root /srv/Faro
```

## OpenFactory

La exportación de estado y el registro funcionan con el binario de Rust. Para el resto instala Node.js 18+ y [OpenFactory 1.24.0](https://github.com/AgentlyLabs/OpenFactory/tree/7be3c9f2095957c8a55387253155bcef825470ca). Puedes utilizar un clon local indicando la ruta absoluta a `src/cli.mjs` en `HARNESS_OPENFACTORY_CLI`.

```sh
npm install -g @agentlylabs/openfactory@1.24.0
harness factory status --json
harness factory config
harness factory register faro
openfactory open --json
```

`config` enseña la configuración antes de registrarla. `register faro` crea `~/.openfactory/factories/faro.json` o usa `OPENFACTORY_HOME`. Conserva los registros existentes y guarda la ruta del ejecutable instalado. Si mueves el proyecto o el binario revisa esa ruta. El comando de estado lee archivos locales sin invocar OpenFactory ni el lanzador del proyecto. Exporta métricas en `facts`, tareas en `working` e intervenciones en `needs`. Omite descripciones, conversaciones y contenido de archivos.

| Orden | Qué consultar |
| --- | --- |
| `harness factory audit` | Criterios cubiertos y aspectos por revisar |
| `harness factory report --json` | Auditoría con historial |
| `harness factory pace` | Entregas, reparaciones y reversiones de los últimos siete días frente a la semana anterior |
| `harness factory usage --days 7 --json` | Conteos locales por cuenta. También admite 30 días |
| `harness factory accounts` | Límites observados mediante los clientes configurados. Puede consultar al proveedor |
| `harness factory watch --facts datos.json --json` | Comparación con los umbrales del proyecto. Conserva el código 1 ante una alerta |

Para probar un umbral, añade un objeto como el siguiente a la configuración de `.openfactory.json` y exporta `harness factory status --json > datos.json` en UTF-8. Las métricas disponibles son `tasks`, `done`, `spec-ready`, `working`, `needs` y, si hay una prueba nocturna registrada, `check-exit`.

```json
{
  "watch": {
    "needs": { "title": "Intervenciones", "max": 0, "why": "Revisar la bandeja antes de continuar" }
  }
}
```

La auditoría es orientativa y puede interpretar mal instrucciones en español. La CLI no invoca `openfactory run`. La creación de copias de trabajo, las aprobaciones y la ejecución pertenecen a SDD o Crew. El uso local y los recibos del proyecto pueden reflejar los mismos tokens. La CLI los presenta por separado. Los informes completos con `--json` pueden incluir identificadores de cuentas y rutas locales.
