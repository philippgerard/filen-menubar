const copy = await window.__TAURI__.core.invoke("about_copy");
document.documentElement.lang = copy.locale;
for (const id of ["version", "description", "licenses"]) {
  document.getElementById(id).textContent = copy[id];
}
