# pcmon (nome provisório)

Monitor e benchmark de PC para Windows. Plano e sensores: [docs/PLANO.md](docs/PLANO.md).

```powershell
# sensores no terminal
cargo run -p pcmon-cli -- watch
cargo run -p pcmon-cli -- info

# janela, em modo de desenvolvimento
cd app
npm install
npm run tauri dev

# verificação
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
```

Com jogo aberto, compile leve: `cargo build -j 2`.
