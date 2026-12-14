// Runs before the dashboard scripts so even a missing router has a recovery path.
if (typeof window !== "undefined" && typeof document !== "undefined") {
  const startupFailed = () => {
    const loading = document.getElementById("startup");
    if (!loading) return;
    loading.textContent = "PlayScope couldn’t load all dashboard files. ";
    const retry = document.createElement("button");
    retry.className = "btn";
    retry.textContent = "Reload dashboard";
    retry.onclick = () => location.reload();
    loading.append(retry);
    loading.setAttribute("role", "alert");
  };
  window.addEventListener("error", (event) => {
    if (event.target?.tagName === "SCRIPT" || event.error) startupFailed();
  }, true);
}
