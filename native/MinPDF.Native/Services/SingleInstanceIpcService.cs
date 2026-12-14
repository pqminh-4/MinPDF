using System;
using System.Collections.Generic;
using System.IO;
using System.IO.Pipes;
using System.Text;
using System.Threading;
using System.Threading.Tasks;

namespace MinPDF.Native.Services;

/// <summary>
/// Windows Named Pipe single-instance coordinator so double-clicking additional `.pdf` files in Explorer
/// focuses the already-running MinPDF Native window and opens them as new tabs instead of spawning duplicate processes.
/// </summary>
public sealed class SingleInstanceIpcService : IDisposable
{
    private const string MutexName = @"Local\MinPDF_Studio_Native_v2_SingleInstance";
    private const string PipeName = "MinPDF_Studio_Native_v2_OpenFilesPipe";

    private Mutex? _mutex;
    private CancellationTokenSource? _cts;
    public bool IsPrimaryInstance { get; private set; }

    public bool TryAcquirePrimary()
    {
        try
        {
            _mutex = new Mutex(true, MutexName, out bool createdNew);
            IsPrimaryInstance = createdNew;
            return createdNew;
        }
        catch
        {
            IsPrimaryInstance = true;
            return true;
        }
    }

    public static bool TryForwardArgsToPrimary(string[] args)
    {
        try
        {
            using var client = new NamedPipeClientStream(".", PipeName, PipeDirection.Out);
            client.Connect(1500);
            using var writer = new StreamWriter(client, Encoding.UTF8) { AutoFlush = true };
            foreach (var a in args)
            {
                if (!string.IsNullOrWhiteSpace(a))
                    writer.WriteLine(a);
            }
            writer.WriteLine("__FOCUS__");
            return true;
        }
        catch
        {
            return false;
        }
    }

    public void StartListening(Action<IReadOnlyList<string>> onPathsReceived)
    {
        if (!IsPrimaryInstance) return;
        _cts = new CancellationTokenSource();
        var ct = _cts.Token;
        _ = Task.Run(async () =>
        {
            while (!ct.IsCancellationRequested)
            {
                try
                {
                    using var server = new NamedPipeServerStream(
                        PipeName, PipeDirection.In, 4, PipeTransmissionMode.Byte, PipeOptions.Asynchronous);
                    await server.WaitForConnectionAsync(ct);
                    using var reader = new StreamReader(server, Encoding.UTF8);
                    var paths = new List<string>();
                    while (await reader.ReadLineAsync(ct) is { } line)
                    {
                        if (line == "__FOCUS__") break;
                        if (!string.IsNullOrWhiteSpace(line)) paths.Add(line);
                    }
                    onPathsReceived(paths);
                }
                catch (OperationCanceledException) { break; }
                catch { await Task.Delay(250, ct); }
            }
        }, ct);
    }

    public void Dispose()
    {
        try { _cts?.Cancel(); } catch { }
        _cts?.Dispose();
        if (IsPrimaryInstance)
        {
            try { _mutex?.ReleaseMutex(); } catch { }
        }
        _mutex?.Dispose();
    }
}
