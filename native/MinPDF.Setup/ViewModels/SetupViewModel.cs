using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Threading;
using System.Threading.Tasks;
using Avalonia;
using Avalonia.Styling;
using CommunityToolkit.Mvvm.ComponentModel;
using CommunityToolkit.Mvvm.Input;
using MinPDF.Setup.Models;
using MinPDF.Setup.Services;

namespace MinPDF.Setup.ViewModels;

public partial class SetupViewModel : ObservableObject
{
    private readonly SetupCliArgs _cli;
    private CancellationTokenSource? _cts;

    [ObservableProperty] private SetupScreenState _screen = SetupScreenState.Express;
    [ObservableProperty] private bool _isVietnamese = true;
    [ObservableProperty] private bool _isDarkTheme = true;
    [ObservableProperty] private bool _isCustomExpanded;

    [ObservableProperty] private InstallScope _scope = InstallScope.CurrentUser;
    [ObservableProperty] private string _installDir = string.Empty;
    [ObservableProperty] private bool _createDesktopShortcut = true;
    [ObservableProperty] private bool _registerPdfAssociation = true;
    [ObservableProperty] private bool _registerExplorerContextMenu = true;
    [ObservableProperty] private bool _launchAfterFinish = true;
    [ObservableProperty] private bool _removeUserDataOnUninstall;

    [ObservableProperty] private ExistingInstallInfo? _existingInstall;
    [ObservableProperty] private int _progressPercent;
    [ObservableProperty] private int _currentStepIndex;
    [ObservableProperty] private string _statusKey = "StepCheck";
    [ObservableProperty] private string _statusDetail = string.Empty;
    [ObservableProperty] private string _errorMessage = string.Empty;

    [ObservableProperty] private string _diskSpaceText = string.Empty;
    [ObservableProperty] private bool _isDiskSpaceLow;

    public event Action? RequestCloseWindow;
    public event Action<bool>? CustomDrawerToggled;

    public SetupViewModel(SetupCliArgs cli)
    {
        _cli = cli;

        _isVietnamese = cli.IsVietnamese ?? true;
        _isDarkTheme = cli.IsDarkTheme ?? true;

        if (cli.Uninstall)
        {
            _screen = SetupScreenState.UninstallConfirm;
            _installDir = !string.IsNullOrWhiteSpace(cli.InstallDir)
                ? cli.InstallDir!
                : InstallEngineService.ResolveUninstallDirFromSelf();
            _scope = cli.Scope ?? InstallEngineService.InferScopeFromPath(_installDir);
            _removeUserDataOnUninstall = cli.RemoveUserData;
        }
        else
        {
            if (OperatingSystem.IsWindows())
                _existingInstall = WindowsIntegrationService.DetectExistingInstall();

            _scope = cli.Scope ?? _existingInstall?.Scope ?? InstallScope.CurrentUser;
            _installDir = !string.IsNullOrWhiteSpace(cli.InstallDir)
                ? cli.InstallDir!
                : (_existingInstall?.InstallLocation ?? InstallEngineService.GetDefaultInstallDir(_scope));
            _createDesktopShortcut = cli.CreateDesktopShortcut ?? !cli.NoShortcuts;
            _registerPdfAssociation = cli.RegisterPdfAssociation ?? !cli.NoAssoc;
            _registerExplorerContextMenu = cli.RegisterExplorerContextMenu ?? !cli.NoAssoc;
        }

        RefreshDiskSpace();
    }

    // Screen visibility helpers
    public bool IsExpressScreen => Screen == SetupScreenState.Express;
    public bool IsInstallingScreen => Screen == SetupScreenState.Installing;
    public bool IsCompletedScreen => Screen == SetupScreenState.Completed;
    public bool IsUninstallConfirmScreen => Screen == SetupScreenState.UninstallConfirm;
    public bool IsUninstallingScreen => Screen == SetupScreenState.Uninstalling;
    public bool IsUninstallCompletedScreen => Screen == SetupScreenState.UninstallCompleted;
    public bool IsErrorScreen => Screen == SetupScreenState.Error;

    public bool IsUpgrade => ExistingInstall != null;
    public bool IsScopeCurrentUser => Scope == InstallScope.CurrentUser;
    public bool IsScopeAllUsers => Scope == InstallScope.AllUsers;
    public string LanguageBadge => IsVietnamese ? "VI" : "EN";

    // Localized live bindings (zero "WebView2" mention anywhere!)
    public string AppTitle => L("AppTitle");
    public string VersionBadge => L("VersionBadge");
    public string SubtitleExpress => L("SubtitleExpress");
    public string ChipPdfium => L("ChipPdfium");
    public string ChipRust => L("ChipRust");
    public string ChipOffline => L("ChipOffline");
    public string PrimaryInstallText => IsUpgrade ? L("UpgradeNow") : L("InstallNow");
    public string UpgradeBannerText => ExistingInstall != null
        ? LocalizationService.Format("UpgradeBanner", IsVietnamese, ExistingInstall.Version)
        : string.Empty;
    public string CustomizeToggleText => IsCustomExpanded ? L("CustomizeHide") : L("CustomizeShow");

    public string ScopeLabel => L("ScopeLabel");
    public string ScopeUserText => L("ScopeUser");
    public string ScopeMachineText => L("ScopeMachine");
    public string FolderLabel => L("FolderLabel");
    public string BrowseBtnText => L("BrowseBtn");
    public string IntegrationsLabel => L("IntegrationsLabel");
    public string OptDesktopText => L("OptDesktop");
    public string OptPdfAssocText => L("OptPdfAssoc");
    public string OptContextMenuText => L("OptContextMenu");

    public string InstallingHeading => IsUpgrade ? L("UpgradingTitle") : L("InstallingTitle");
    public string CurrentStatusText => L(StatusKey);
    public string ProgressPercentText => $"{ProgressPercent}%";

    public string DoneTitle => L("DoneTitle");
    public string DoneSubtitle => IsUpgrade ? L("DoneUpgradeSubtitle") : L("DoneSubtitle");
    public string SummaryPathLabel => L("SummaryPath");
    public string SummaryIntegrationsLabel => L("SummaryIntegrations");
    public string SummaryIntegrationsValue
    {
        get
        {
            var tags = new List<string> { L("TagStartMenu") };
            if (CreateDesktopShortcut) tags.Add(L("TagDesktop"));
            if (RegisterPdfAssociation) tags.Add(L("TagPdfAssoc"));
            if (RegisterExplorerContextMenu) tags.Add(L("TagContextMenu"));
            return string.Join("  •  ", tags);
        }
    }
    public string LaunchAfterFinishText => L("LaunchAfterFinish");
    public string OpenDefaultAppsText => L("OpenDefaultApps");
    public string FinishPrimaryText => LaunchAfterFinish ? L("FinishAndLaunch") : L("FinishClose");

    public string UninstallTitle => L("UninstallTitle");
    public string UninstallSubtitle => L("UninstallSubtitle");
    public string UninstallKeepLocationLabel => L("UninstallKeepLocation");
    public string UninstallRemoveDataText => L("UninstallRemoveData");
    public string UninstallActionText => L("UninstallAction");
    public string CancelActionText => L("CancelAction");
    public string UninstallingHeading => L("UninstallingTitle");
    public string UninstallDoneTitle => L("UninstallDoneTitle");
    public string UninstallDoneSubtitle => L("UninstallDoneSubtitle");

    public string ErrorTitle => L("ErrorTitle");
    public string RetryActionText => L("RetryAction");
    public string CloseActionText => L("CloseAction");
    public string TipThemeText => L("TipTheme");
    public string TipLangText => L("TipLang");
    public string TipMinimizeText => L("TipMinimize");
    public string TipCloseText => L("TipClose");

    public bool IsBusy => Screen is SetupScreenState.Installing or SetupScreenState.Uninstalling;

    private string L(string key) => LocalizationService.Get(key, IsVietnamese);

    partial void OnScreenChanged(SetupScreenState value)
    {
        OnPropertyChanged(nameof(IsExpressScreen));
        OnPropertyChanged(nameof(IsInstallingScreen));
        OnPropertyChanged(nameof(IsCompletedScreen));
        OnPropertyChanged(nameof(IsUninstallConfirmScreen));
        OnPropertyChanged(nameof(IsUninstallingScreen));
        OnPropertyChanged(nameof(IsUninstallCompletedScreen));
        OnPropertyChanged(nameof(IsErrorScreen));
    }

    partial void OnIsCustomExpandedChanged(bool value)
    {
        OnPropertyChanged(nameof(CustomizeToggleText));
        CustomDrawerToggled?.Invoke(value);
    }

    partial void OnScopeChanged(InstallScope value)
    {
        OnPropertyChanged(nameof(IsScopeCurrentUser));
        OnPropertyChanged(nameof(IsScopeAllUsers));
        // Auto-switch default install path unless user entered a custom non-default folder
        string userDef = InstallEngineService.GetDefaultInstallDir(InstallScope.CurrentUser);
        string machineDef = InstallEngineService.GetDefaultInstallDir(InstallScope.AllUsers);
        if (string.IsNullOrWhiteSpace(InstallDir) ||
            InstallDir.Equals(userDef, StringComparison.OrdinalIgnoreCase) ||
            InstallDir.Equals(machineDef, StringComparison.OrdinalIgnoreCase))
        {
            InstallDir = InstallEngineService.GetDefaultInstallDir(value);
        }
    }

    partial void OnInstallDirChanged(string value) => RefreshDiskSpace();
    partial void OnStatusKeyChanged(string value) => OnPropertyChanged(nameof(CurrentStatusText));
    partial void OnProgressPercentChanged(int value) => OnPropertyChanged(nameof(ProgressPercentText));
    partial void OnLaunchAfterFinishChanged(bool value) => OnPropertyChanged(nameof(FinishPrimaryText));

    partial void OnIsVietnameseChanged(bool value)
    {
        RefreshDiskSpace();
        NotifyAllLocalizedProperties();
    }

    private void NotifyAllLocalizedProperties()
    {
        foreach (var prop in new[]
        {
            nameof(LanguageBadge), nameof(AppTitle), nameof(VersionBadge), nameof(SubtitleExpress),
            nameof(ChipPdfium), nameof(ChipRust), nameof(ChipOffline), nameof(PrimaryInstallText),
            nameof(UpgradeBannerText), nameof(CustomizeToggleText), nameof(ScopeLabel),
            nameof(ScopeUserText), nameof(ScopeMachineText), nameof(FolderLabel), nameof(BrowseBtnText),
            nameof(IntegrationsLabel), nameof(OptDesktopText), nameof(OptPdfAssocText),
            nameof(OptContextMenuText), nameof(InstallingHeading), nameof(CurrentStatusText),
            nameof(DoneTitle), nameof(DoneSubtitle), nameof(SummaryPathLabel),
            nameof(SummaryIntegrationsLabel), nameof(SummaryIntegrationsValue),
            nameof(LaunchAfterFinishText), nameof(OpenDefaultAppsText), nameof(FinishPrimaryText),
            nameof(UninstallTitle), nameof(UninstallSubtitle), nameof(UninstallKeepLocationLabel),
            nameof(UninstallRemoveDataText), nameof(UninstallActionText), nameof(CancelActionText),
            nameof(UninstallingHeading), nameof(UninstallDoneTitle), nameof(UninstallDoneSubtitle),
            nameof(ErrorTitle), nameof(RetryActionText), nameof(CloseActionText),
            nameof(TipThemeText), nameof(TipLangText), nameof(TipMinimizeText), nameof(TipCloseText)
        })
        {
            OnPropertyChanged(prop);
        }
    }

    public void RefreshDiskSpace()
    {
        var (_, formatted, low) = InstallEngineService.QueryDriveSpace(InstallDir);
        IsDiskSpaceLow = low;
        DiskSpaceText = LocalizationService.Format(
            low ? "DiskSpaceLow" : "DiskSpaceFmt",
            IsVietnamese,
            InstallEngineService.EstimatedInstallSizeMb,
            formatted);
    }

    [RelayCommand]
    public void ToggleLanguage() => IsVietnamese = !IsVietnamese;

    [RelayCommand]
    public void ToggleTheme()
    {
        IsDarkTheme = !IsDarkTheme;
        if (Application.Current != null)
        {
            Application.Current.RequestedThemeVariant = IsDarkTheme ? ThemeVariant.Dark : ThemeVariant.Light;
        }
    }

    [RelayCommand]
    public void ToggleCustomDrawer() => IsCustomExpanded = !IsCustomExpanded;

    [RelayCommand]
    public void SetScope(string scopeName)
    {
        Scope = scopeName.Equals("AllUsers", StringComparison.OrdinalIgnoreCase)
            ? InstallScope.AllUsers
            : InstallScope.CurrentUser;
    }

    public InstallOptions BuildInstallOptions() => new()
    {
        PayloadDir = !string.IsNullOrWhiteSpace(_cli.PayloadDir) ? _cli.PayloadDir! : AppContext.BaseDirectory,
        InstallDir = InstallDir.Trim(),
        Scope = Scope,
        CreateDesktopShortcut = CreateDesktopShortcut,
        CreateStartMenuShortcut = _cli.CreateStartMenuShortcut ?? true,
        RegisterPdfAssociation = RegisterPdfAssociation,
        RegisterExplorerContextMenu = RegisterExplorerContextMenu,
        RegisterAppsAndFeatures = _cli.RegisterAppsAndFeatures ?? true,
        IsVietnamese = IsVietnamese
    };

    [RelayCommand]
    public async Task StartInstallAsync()
    {
        var opts = BuildInstallOptions();
        var (valid, err) = InstallEngineService.ValidateTargetDirectory(opts.InstallDir, opts.PayloadDir);
        if (!valid)
        {
            ErrorMessage = err ?? "Invalid install directory.";
            Screen = SetupScreenState.Error;
            return;
        }

        // Automatically elevate via Windows UAC if installing for All Users or into a protected folder.
        // Signal ExitElevationHandoff (99) so SFX stub keeps temp payload alive until elevated child finishes!
        if (InstallEngineService.RequiresElevation(opts.Scope, opts.InstallDir))
        {
            var (launched, exitCode) = InstallEngineService.TryRelaunchElevated(
                opts,
                isDarkTheme: IsDarkTheme,
                silent: false,
                waitForExit: false);
            if (launched)
            {
                Program.PendingExitCode = exitCode; // 99 -> SFX stub leaves payload for elevated child
                RequestCloseWindow?.Invoke();
                return;
            }
            ErrorMessage = L("UacCancelled");
            Screen = SetupScreenState.Error;
            return;
        }

        IsCustomExpanded = false;
        Screen = SetupScreenState.Installing;
        ProgressPercent = 4;
        CurrentStepIndex = 0;
        StatusKey = "StepCheck";
        StatusDetail = string.Empty;

        _cts?.Cancel();
        _cts = new CancellationTokenSource();

        var progress = new Progress<InstallProgressReport>(rep =>
        {
            ProgressPercent = rep.Percent;
            CurrentStepIndex = rep.StepIndex;
            StatusKey = rep.StatusKey;
            StatusDetail = rep.Detail ?? string.Empty;
        });

        try
        {
            await Task.Run(() => InstallEngineService.RunInstallAsync(opts, progress, _cts.Token));
            OnPropertyChanged(nameof(SummaryIntegrationsValue));
            Screen = SetupScreenState.Completed;
        }
        catch (Exception ex)
        {
            ErrorMessage = ex.Message;
            Screen = SetupScreenState.Error;
        }
    }

    [RelayCommand]
    public async Task StartUninstallAsync()
    {
        // If running directly from inside the install folder, hand off to a self-deleting temp copy first
        if (!_cli.UninstallFromTemp)
        {
            var (handedOff, cancelled, _) = InstallEngineService.TrySpawnTempUninstallerIfNeeded(
                InstallDir, Scope, RemoveUserDataOnUninstall, silent: false, IsVietnamese, IsDarkTheme);
            if (cancelled)
            {
                ErrorMessage = L("UacCancelled");
                Screen = SetupScreenState.Error;
                return;
            }
            if (handedOff)
            {
                RequestCloseWindow?.Invoke();
                return;
            }
        }

        Screen = SetupScreenState.Uninstalling;
        ProgressPercent = 10;
        StatusKey = "StepUninstallClose";

        _cts?.Cancel();
        _cts = new CancellationTokenSource();
        var progress = new Progress<InstallProgressReport>(rep =>
        {
            ProgressPercent = rep.Percent;
            CurrentStepIndex = rep.StepIndex;
            StatusKey = rep.StatusKey;
        });

        try
        {
            await Task.Run(() => InstallEngineService.RunUninstallAsync(InstallDir, Scope, RemoveUserDataOnUninstall, progress, _cts.Token));
            Screen = SetupScreenState.UninstallCompleted;
        }
        catch (Exception ex)
        {
            ErrorMessage = ex.Message;
            Screen = SetupScreenState.Error;
        }
    }

    [RelayCommand]
    public void Finish()
    {
        if (Screen == SetupScreenState.Completed && LaunchAfterFinish)
        {
            string exe = Path.Combine(InstallDir, "MinPDF.exe");
            if (File.Exists(exe))
            {
                try
                {
                    Process.Start(new ProcessStartInfo
                    {
                        FileName = exe,
                        WorkingDirectory = InstallDir,
                        UseShellExecute = true
                    });
                }
                catch { }
            }
        }
        else if (Screen == SetupScreenState.UninstallCompleted)
        {
            InstallEngineService.ScheduleTempSelfCleanupIfTemp();
        }

        RequestCloseWindow?.Invoke();
    }

    [RelayCommand]
    public void OpenWindowsDefaultApps()
    {
        try
        {
            Process.Start(new ProcessStartInfo
            {
                FileName = "ms-settings:defaultapps",
                UseShellExecute = true
            });
        }
        catch { }
    }

    [RelayCommand]
    public void RetryFromError()
    {
        ErrorMessage = string.Empty;
        Screen = _cli.Uninstall ? SetupScreenState.UninstallConfirm : SetupScreenState.Express;
    }

    public void CancelIfBusy()
    {
        try { _cts?.Cancel(); } catch { }
    }

    public void OnWindowClosingCleanup()
    {
        if (_cli.UninstallFromTemp || _cli.Elevated)
            InstallEngineService.ScheduleTempSelfCleanupIfTemp();
    }

    [RelayCommand]
    public void CloseWindow()
    {
        if (IsBusy) return;
        OnWindowClosingCleanup();
        RequestCloseWindow?.Invoke();
    }
}
