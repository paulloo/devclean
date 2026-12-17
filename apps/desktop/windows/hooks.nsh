!macro NSIS_HOOK_POSTINSTALL
  ; Safely append $INSTDIR to PATH via PowerShell to avoid NSIS string-length truncation
  ; and automatically broadcast WM_SETTINGCHANGE so new terminals see `devclean` immediately.
  nsExec::ExecToLog 'powershell.exe -NoProfile -NonInteractive -WindowStyle Hidden -ExecutionPolicy Bypass -Command "$$dir = ''$INSTDIR''.TrimEnd(''\''); $$isAdmin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator); $$scope = if ($$isAdmin -and $$dir.StartsWith($$env:ProgramFiles, [StringComparison]::OrdinalIgnoreCase)) { ''Machine'' } else { ''User'' }; $$cur = [Environment]::GetEnvironmentVariable(''Path'', $$scope); $$parts = @(); if ($$cur) { $$parts = $$cur -split '';'' | Where-Object { $$_ -and $$_.Trim() -ne '''' } }; if (-not ($$parts | Where-Object { $$_.TrimEnd(''\'') -ieq $$dir })) { $$parts += $$dir; [Environment]::SetEnvironmentVariable(''Path'', ($$parts -join '';''), $$scope) }"'
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ; Remove $INSTDIR from both User and (if elevated) Machine PATH on uninstall.
  nsExec::ExecToLog 'powershell.exe -NoProfile -NonInteractive -WindowStyle Hidden -ExecutionPolicy Bypass -Command "$$dir = ''$INSTDIR''.TrimEnd(''\''); $$isAdmin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator); $$scopes = if ($$isAdmin) { @(''User'', ''Machine'') } else { @(''User'') }; foreach ($$scope in $$scopes) { $$cur = [Environment]::GetEnvironmentVariable(''Path'', $$scope); if ($$cur) { $$parts = $$cur -split '';'' | Where-Object { $$_ -and $$_.Trim() -ne '''' -and $$_.TrimEnd(''\'') -ine $$dir }; [Environment]::SetEnvironmentVariable(''Path'', ($$parts -join '';''), $$scope) } }"'
!macroend
