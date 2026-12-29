//! Standalone examples for new SDD projects. Generation only writes fixed paths.
use crate::project::{Kind, Project};
use anyhow::{bail, ensure, Context, Result};
use std::{fs, io::Write, path::Path};

fn write_new(path: &Path, text: &str) -> Result<()> {
    let mut file = fs::File::create_new(path)
        .with_context(|| format!("No se puede crear {} sin sobrescribir", path.display()))?;
    file.write_all(text.as_bytes())?;
    Ok(())
}

pub fn scaffold(p: &Project, stack: &str) -> Result<()> {
    if matches!(stack, "custom" | "roblox") {
        return Ok(());
    }
    let (title, steps, files): (&str, &str, &[(&str, &str)]) = match stack {
        "web" | "mobile" => (
            if stack == "mobile" {
                "Lista móvil · PWA"
            } else {
                "Lista web"
            },
            WEB_STEPS,
            &[
                ("style.css", STYLE),
                ("model.mjs", MODEL),
                ("model.test.mjs", MODEL_TEST),
                ("main.mjs", MAIN_JS),
            ],
        ),
        "desktop" => (
            "Lista de escritorio",
            DESKTOP_STEPS,
            &[("main.py", DESKTOP), ("test_main.py", DESKTOP_TEST)],
        ),
        "rust" => (
            "Contador de texto en Rust",
            RUST_STEPS,
            &[
                ("Cargo.toml", MANIFEST),
                (".cargo/config.toml", "[build]\njobs = 2\n"),
                (".gitignore", "/target/\n"),
                ("src/main.rs", RUST_APP),
            ],
        ),
        _ => bail!("Tipo de proyecto desconocido"),
    };
    ensure!(
        p.kind == Kind::Sdd
            && fs::symlink_metadata(&p.root)?.is_dir()
            && p.root.canonicalize()? == p.root,
        "Se necesita una raíz SDD real y sin enlaces"
    );
    let guide = p.root.join("ARRANQUE.md");
    ensure!(
        matches!(fs::symlink_metadata(&guide),Err(e) if e.kind()==std::io::ErrorKind::NotFound),
        "No se sobrescribirá ARRANQUE.md"
    );
    // Claim every directory exclusively. Never descend into an existing tree.
    let app = p.root.join("app");
    fs::create_dir(&app)
        .context("Se necesita una carpeta app nueva, sin archivos ni enlaces previos")?;
    if stack == "rust" {
        fs::create_dir(app.join(".cargo"))?;
        fs::create_dir(app.join("src"))?;
    }
    for (name, text) in files {
        write_new(&app.join(name), text)?;
    }
    let mut steps = steps.to_owned();
    if matches!(stack, "web" | "mobile") {
        let link = if stack == "mobile" {
            write_new(&app.join("manifest.webmanifest"), PWA_MANIFEST)?;
            write_new(&app.join("worker.js"), WORKER)?;
            write_new(&app.join("icon.svg"), ICON)?;
            // Keep the PWA service worker away from the plain web example.
            steps = steps.replace("8000", "8001");
            steps.push_str(PWA_STEPS);
            r#"<link rel="manifest" href="./manifest.webmanifest">"#
        } else {
            ""
        };
        write_new(
            &app.join("index.html"),
            &HTML.replace("<!-- manifest -->", link),
        )?;
    }
    let next = "Desde la raíz ejecuta `harness doctor` y revisa `init.config.sh`. \
                Las pruebas del ejemplo se ejecutan aparte hasta que configures el adaptador de informes de SDD. \
                Describe el próximo comportamiento y su criterio de aceptación antes de ampliar la aplicación.";
    write_new(
        &guide,
        &format!("# {title}\n\n{steps}\n## Siguiente cambio\n\n{next}\n"),
    )
}

const WEB_STEPS: &str = r#"La lista debe aceptar tareas, marcarlas como hechas y mostrar cuántas faltan. Se conserva en el navegador si permite almacenamiento local.

1. Desde la raíz ejecuta `node --test app/model.test.mjs` con Node.js 18 o posterior.
2. Sirve solo la aplicación con `python3 -m http.server 8000 --bind 127.0.0.1 --directory app`. En Windows puedes usar `py -3` en lugar de `python3`.
3. Abre [la lista](http://127.0.0.1:8000/), añade dos tareas y marca una con la barra espaciadora. Debe quedar una pendiente. Recarga y comprueba que se mantiene.
4. Para detener el servidor pulsa Ctrl+C.
"#;

const PWA_STEPS: &str = r#"
## Uso móvil

La PWA usa un manifiesto y un servicio de caché local. Después de la primera carga espera a que el servicio se active, desconecta la red y recarga. La lista debe seguir disponible. Para añadirla a la pantalla de inicio usa el menú del navegador cuando esté disponible. Un teléfono requiere su propio servidor local o un origen HTTPS de confianza. Cambia la versión de caché en `worker.js` cuando cambies los archivos.
"#;

const HTML: &str = r##"<!doctype html>
<html lang="es">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width,initial-scale=1">
  <meta name="theme-color" content="#184e43">
  <title>Mi lista</title>
  <link rel="stylesheet" href="./style.css">
  <!-- manifest -->
  <script type="module" src="./main.mjs"></script>
</head>
<body>
  <main>
    <h1>Mi lista</h1>
    <form>
      <label for="task">Nueva tarea</label>
      <div><input id="task" required maxlength="120" autocomplete="off"><button>Añadir</button></div>
    </form>
    <p role="status"></p>
    <ul></ul>
  </main>
</body>
</html>
"##;

const STYLE: &str = r#"* { box-sizing: border-box; }
body { margin: 0; font: 1.1rem/1.5 system-ui, sans-serif; color: #173b32; background: #f3f6eb; }
main { width: min(100%, 38rem); margin: 7vh auto; padding: 1.25rem; }
h1 { font-size: clamp(2.6rem, 9vw, 4.2rem); letter-spacing: -.05em; margin: 0 0 1rem; }
div, li, li label { display: flex; gap: .7rem; align-items: center; }
div, li { flex-wrap: wrap; margin-top: .4rem; }
input, button { font: inherit; border: 1px solid #426d60; border-radius: .6rem; padding: .7rem; }
button { color: white; background: #184e43; cursor: pointer; }
:focus-visible { outline: 3px solid #ad4b1e; outline-offset: 3px; }
#task, li label { min-width: 0; flex: 1; overflow-wrap: anywhere; }
ul { padding: 0; }
li { border-top: 1px solid #99b5a6; padding: .6rem 0; }
li button { background: transparent; color: #184e43; }
input[type=checkbox] { width: 1.4rem; height: 1.4rem; accent-color: #184e43; flex-shrink: 0; }
:checked + span { text-decoration: line-through; }
"#;

const MODEL: &str = r#"export function add(items, text) {
  const title = text.trim();
  if (!title) return false;
  items.push({ title, done: false });
  return true;
}

export function remaining(items) {
  return items.filter(item => !item.done).length;
}
"#;

const MODEL_TEST: &str = r#"import test from 'node:test';
import assert from 'node:assert/strict';
import { add, remaining } from './model.mjs';

test('omite espacios y cuenta solo tareas pendientes', () => {
  const items = [];
  assert.equal(add(items, '  '), false);
  add(items, ' Leer ');
  add(items, 'Revisar');
  assert.equal(items[0].title, 'Leer');
  assert.equal(remaining(items), 2);
  items[0].done = true;
  assert.equal(remaining(items), 1);
});
"#;

const MAIN_JS: &str = r#"import { add, remaining } from './model.mjs';

const form = document.querySelector('form');
const input = document.querySelector('#task');
const list = document.querySelector('ul');
const status = document.querySelector('[role=status]');
const key = 'mi-lista:' + location.pathname;
let items = [];
try {
  const saved = JSON.parse(localStorage.getItem(key));
  if (Array.isArray(saved) && saved.every(x => typeof x?.title === 'string' && typeof x.done === 'boolean')) items = saved;
} catch { /* El almacenamiento puede estar desactivado. */ }

function update() {
  status.textContent = 'Pendientes · ' + remaining(items);
  try { localStorage.setItem(key, JSON.stringify(items)); }
  catch { status.textContent += ' · Solo durante esta sesión'; }
}

function render() {
  list.replaceChildren();
  items.forEach((item, index) => {
    const row = document.createElement('li');
    const label = document.createElement('label');
    const box = document.createElement('input');
    box.type = 'checkbox';
    box.checked = item.done;
    box.onchange = () => { item.done = box.checked; update(); };
    const title = document.createElement('span');
    title.textContent = item.title;
    label.append(box, title);
    const remove = document.createElement('button');
    remove.textContent = 'Quitar';
    remove.setAttribute('aria-label', 'Quitar ' + item.title);
    remove.onclick = () => { items.splice(index, 1); render(); input.focus(); };
    row.append(label, remove);
    list.append(row);
  });
  update();
}

form.onsubmit = event => {
  event.preventDefault();
  if (add(items, input.value)) { form.reset(); render(); }
  input.focus();
};
render();
if (document.querySelector('link[rel=manifest]') && 'serviceWorker' in navigator) {
  navigator.serviceWorker.register('./worker.js').catch(() => {
    status.textContent += ' · Sin caché para uso offline';
  });
}
"#;

const PWA_MANIFEST: &str = r##"{
  "name": "Mi lista de tareas",
  "short_name": "Mi lista",
  "start_url": "./",
  "display": "standalone",
  "background_color": "#f3f6eb",
  "theme_color": "#184e43",
  "icons": [{"src":"./icon.svg","sizes":"any","type":"image/svg+xml"}]
}
"##;
const ICON: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100">
  <rect width="100" height="100" rx="22" fill="#184e43"/>
  <path d="M23 50l18 18 36-38" fill="none" stroke="white" stroke-width="10"/>
</svg>
"##;
const WORKER: &str = r#"const cacheName = 'mi-lista-v1-' + self.registration.scope;
const files = ['./', './index.html', './main.mjs', './model.mjs', './style.css', './manifest.webmanifest', './icon.svg'];
self.addEventListener('install', event => {
  event.waitUntil(caches.open(cacheName).then(cache => cache.addAll(files)));
});
self.addEventListener('fetch', event => {
  if (event.request.method !== 'GET') return;
  if (!files.some(file => new URL(file, self.registration.scope).href === event.request.url)) return;
  event.respondWith(caches.open(cacheName).then(cache => cache.match(event.request))
    .then(hit => hit || fetch(event.request)));
});
"#;

const DESKTOP_STEPS: &str = r#"Crea una lista de pendientes durante la sesión. Necesitas Python 3 y, para la ventana, Tkinter.

1. Ejecuta `python3 -m unittest discover -s app`. Las pruebas funcionan sin escritorio.
2. Abre `python3 app/main.py`, escribe una tarea y pulsa Intro. Selecciónala y pulsa **Completar** para retirarla.
3. Cierra la ventana para vaciar la lista. En Windows usa `py -3` en lugar de `python3`.
"#;
const DESKTOP: &str = r#"def add(items, text):
    title = text.strip()
    if not title:
        return False
    items.append(title)
    return True


def main():
    import tkinter as tk
    from tkinter import ttk

    root = tk.Tk()
    root.title("Mi lista")
    root.minsize(320, 280)
    panel = ttk.Frame(root, padding=16)
    panel.pack(fill="both", expand=True)
    ttk.Label(panel, text="Nueva tarea").pack(anchor="w")
    field = ttk.Entry(panel)
    field.pack(fill="x", pady=6)
    items = []
    pending = tk.Listbox(panel)

    def submit(event=None):
        if add(items, field.get()):
            pending.insert(tk.END, items[-1])
            field.delete(0, tk.END)
        field.focus_set()

    def complete():
        selected = pending.curselection()
        if selected:
            items.pop(selected[0])
            pending.delete(selected[0])

    field.bind("<Return>", submit)
    ttk.Button(panel, text="Añadir", command=submit).pack(fill="x")
    pending.pack(fill="both", expand=True, pady=8)
    ttk.Button(panel, text="Completar", command=complete).pack(fill="x")
    field.focus_set()
    root.mainloop()


if __name__ == "__main__":
    main()
"#;

const DESKTOP_TEST: &str = r#"import unittest
from main import add


class Tasks(unittest.TestCase):
    def test_add(self):
        items = []
        self.assertFalse(add(items, "  "))
        self.assertTrue(add(items, " Leer "))
        self.assertEqual(items, ["Leer"])
"#;

const RUST_STEPS: &str = r#"Cuenta palabras y caracteres de un texto con la biblioteca estándar de Rust.

1. Desde la raíz entra en `app` con `cd app`. Necesitas Cargo y Rust.
2. Ejecuta `cargo test --offline` y después `cargo run --offline -- "Hola mundo"`.
3. El resultado debe indicar dos palabras y diez caracteres, incluido el espacio. El proyecto limita la compilación a dos trabajos en paralelo.
"#;

const MANIFEST: &str = r#"[package]
name = "contador"
version = "0.1.0"
edition = "2021"
publish = false
"#;

const RUST_APP: &str = r#"fn count(text: &str) -> (usize, usize) {
    (text.split_whitespace().count(), text.chars().count())
}

fn main() {
    let text = std::env::args().skip(1).collect::<Vec<_>>().join(" ");
    let (words, chars) = count(&text);
    println!("Palabras {words} · Caracteres {chars}");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_letters_instead_of_bytes() {
        assert_eq!(count("Hola mundo"), (2, 10));
        assert_eq!(count("un año"), (2, 6));
        assert_eq!(count(""), (0, 0));
    }
}
"#;

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> Result<(tempfile::TempDir, Project)> {
        let temp = tempfile::tempdir()?;
        let root = temp.path().canonicalize()?;
        Ok((
            temp,
            Project {
                root,
                kind: Kind::Sdd,
                power: None,
            },
        ))
    }

    #[test]
    fn starters_are_exclusive_and_leave_the_harness_alone() -> Result<()> {
        for (stack, entry) in [
            ("web", "index.html"),
            ("mobile", "worker.js"),
            ("desktop", "main.py"),
            ("rust", "src/main.rs"),
        ] {
            let (_temp, p) = fixture()?;
            let config = p.root.join("init.config.sh");
            fs::write(&config, "original")?;
            scaffold(&p, stack)?;
            assert!(p.root.join("app").join(entry).is_file());
            assert_eq!(fs::read_to_string(config)?, "original");
            assert!(p.root.join("ARRANQUE.md").is_file());
            if stack == "mobile" {
                let manifest: serde_json::Value = serde_json::from_str(PWA_MANIFEST)?;
                assert_eq!(manifest["display"], "standalone");
            }
            assert!(scaffold(&p, stack).is_err());
        }
        Ok(())
    }

    #[test]
    fn skips_existing_files_and_external_projects() -> Result<()> {
        let (_temp, mut p) = fixture()?;
        scaffold(&p, "custom")?;
        scaffold(&p, "roblox")?;
        assert!(scaffold(&p, "../other").is_err());
        p.kind = Kind::Roblox;
        assert!(scaffold(&p, "rust").is_err());
        assert!(fs::read_dir(&p.root)?.next().is_none());
        p.kind = Kind::Sdd;
        fs::write(p.root.join("ARRANQUE.md"), "original")?;
        assert!(scaffold(&p, "web").is_err());
        assert!(!p.root.join("app").exists());
        Ok(())
    }

    #[test]
    #[cfg(unix)]
    fn refuses_linked_output() -> Result<()> {
        use std::os::unix::fs::symlink;
        let (_temp, p) = fixture()?;
        let outside = tempfile::tempdir()?;
        symlink(outside.path(), p.root.join("app"))?;
        assert!(scaffold(&p, "web").is_err());
        fs::remove_file(p.root.join("app"))?;
        symlink(outside.path().join("missing"), p.root.join("ARRANQUE.md"))?;
        assert!(scaffold(&p, "mobile").is_err());
        assert!(fs::read_dir(outside.path())?.next().is_none());
        Ok(())
    }
}
