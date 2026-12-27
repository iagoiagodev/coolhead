# pcmon (nome provisório)

Monitor e benchmark de PC para Windows. Plano e sensores: [docs/PLANO.md](docs/PLANO.md).

```powershell
# sensores no terminal
cargo run -p pcmon-cli -- watch
cargo run -p pcmon-cli -- watch --fps   # FPS: terminal aberto como administrador
cargo run -p pcmon-cli -- info

# janela, em modo de desenvolvimento
cd app
npm install
npm run tauri dev

# verificação
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
```

Temperatura e consumo da CPU precisam do driver PawnIO instalado e do app aberto como administrador.
Sem isso, o resto funciona e o app diz o motivo.

Com jogo aberto, compile leve: `cargo build -j 2`.
