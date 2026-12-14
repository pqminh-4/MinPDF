using System;
using System.IO;
using System.Linq;
using Avalonia;
using Avalonia.Controls;
using Avalonia.Input;
using Avalonia.Interactivity;
using Avalonia.Platform.Storage;
using MinPDF.Setup.Models;
using MinPDF.Setup.ViewModels;

namespace MinPDF.Setup.Views;

public partial class SetupWindow : Window
{
    private const double CompactHeight = 486;
    private const double ExpandedHeight = 632;

    private SetupViewModel? Vm => DataContext as SetupViewModel;

    public SetupWindow()
    {
        InitializeComponent();

        DataContextChanged += (_, _) => BindViewModel();
        Opened += (_, _) => UpdateScopeHighlights();
        Closing += (_, e) =>
        {
            if (Vm?.IsBusy == true)
            {
                e.Cancel = true;
                return;
            }
            Vm?.OnWindowClosingCleanup();
        };
        AddHandler(KeyDownEvent, OnWindowKeyDown, RoutingStrategies.Tunnel);
    }

    private void BindViewModel()
    {
        if (Vm == null) return;
        Vm.RequestCloseWindow += () => Close();
        Vm.CustomDrawerToggled += expanded =>
        {
            Height = expanded ? ExpandedHeight : CompactHeight;
            UpdateScopeHighlights();
        };
        Vm.PropertyChanged += (_, e) =>
        {
            if (e.PropertyName is nameof(SetupViewModel.Scope))
                UpdateScopeHighlights();
        };
    }

    private void UpdateScopeHighlights()
    {
        if (Vm == null) return;
        ScopeUserBtn.Classes.Set("active", Vm.Scope == InstallScope.CurrentUser);
        ScopeMachineBtn.Classes.Set("active", Vm.Scope == InstallScope.AllUsers);
    }

    private void OnTitleBarPointerPressed(object? sender, PointerPressedEventArgs e)
    {
        if (e.GetCurrentPoint(this).Properties.IsLeftButtonPressed)
            BeginMoveDrag(e);
    }

    private void OnMinimizeClick(object? sender, RoutedEventArgs e) =>
        WindowState = WindowState.Minimized;

    private async void OnBrowseFolderClick(object? sender, RoutedEventArgs e)
    {
        if (Vm == null) return;
        var folders = await StorageProvider.OpenFolderPickerAsync(new FolderPickerOpenOptions
        {
            Title = Vm.IsVietnamese ? "Chọn thư mục cài đặt MinPDF Studio" : "Choose MinPDF Studio Install Folder",
            AllowMultiple = false
        });

        var picked = folders.FirstOrDefault()?.TryGetLocalPath();
        if (!string.IsNullOrWhiteSpace(picked))
        {
            // Keep clean MinPDF leaf folder if user picked a generic parent like D:\Apps
            string name = Path.GetFileName(picked.TrimEnd('\\', '/'));
            Vm.InstallDir = name.Equals("MinPDF", StringComparison.OrdinalIgnoreCase)
                ? picked
                : Path.Combine(picked, "MinPDF");
        }
    }

    private void OnWindowKeyDown(object? sender, KeyEventArgs e)
    {
        if (Vm == null) return;
        if (e.Key == Key.Escape && (Vm.IsExpressScreen || Vm.IsUninstallConfirmScreen || Vm.IsCompletedScreen || Vm.IsUninstallCompletedScreen || Vm.IsErrorScreen))
        {
            Vm.CloseWindow();
            e.Handled = true;
        }
    }
}
