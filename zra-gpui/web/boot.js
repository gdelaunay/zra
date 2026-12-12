// Amorce du client wasm. Fichier à part (pas de script inline : CSP du
// daemon). `scripts/build-client.mjs` remplace les deux noms hashés.
import init from './{{GLUE}}'

try {
  await init({ module_or_path: new URL('./{{WASM}}', import.meta.url) })
} catch (error) {
  console.error(error)
  const message = document.createElement('pre')
  message.id = 'boot-error'
  message.textContent = String(error)
  document.body.append(message)
}
