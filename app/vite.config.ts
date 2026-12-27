import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";

export default defineConfig({
  plugins: [react()],
  clearScreen: false,
  // A janela só aceita arquivos do próprio app, então nada vira endereço data:.
  build: { assetsInlineLimit: 0, rolldownOptions: { input: ["index.html", "overlay.html"] } },
  server: { port: 1420, strictPort: true, watch: { ignored: ["**/src-tauri/**"] } },
});
