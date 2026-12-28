# LibreHardwareMonitor

`crates/pcmon-core/src/super_io.rs` usa tabelas de chips e endereços adaptadas do
[LibreHardwareMonitor](https://github.com/LibreHardwareMonitor/LibreHardwareMonitor), commit `c511dc8c`, arquivos
`LpcIO.cs`, `Nct677X.cs`, `IT87XX.cs` e `RawSuperIoRegister.cs`. Só a leitura foi adaptada: nada que controla ventoinha.

Copyright (C) LibreHardwareMonitor and Contributors.
Partial Copyright (C) Michael Möller <mmoeller@openhardwaremonitor.org> and Contributors.

Licença: MPL-2.0, em `LICENSE`. Ela vale para esse arquivo, que está em
https://github.com/iagoiagodev/coolhead/blob/main/crates/pcmon-core/src/super_io.rs. O resto do Coolhead é MIT.
