// `quorum zip [folder]` — isolierter `.quorum`-Sandbox-ZIP-Export für Node-CLI.
import { existsSync, statSync } from 'node:fs';
import { createSandboxZip, listSandboxExports, type SandboxZipOptions } from '../core/ide/sandbox-zip';
import { resolvePath } from './args';

const ZIP_HELP = `Usage:
  quorum zip [folder] [options]

Options:
  -o, --out <file.zip>       Explicit output archive path (default: .quorum/exports/<name>.zip)
      --name <stem>          Archive base name inside .quorum/exports/
      --path <rel>           Archive only specific relative file/folder (repeatable)
      --exclude <pattern>    Exclude filename, path or *.ext (repeatable)
      --exclude-hidden       Skip all dotfiles and hidden directories
      --include-secrets      Include .env / key / pem files (blocked by default)
      --include-ignored      Include build/cache dirs like target, node_modules, dist
      --list                 List existing exports in .quorum/exports/
      --json                 Print machine-readable JSON report
  -h, --help                 Show this help
`;

function formatBytesShort(bytes: number): string {
  if (bytes >= 1024 * 1024) {
    return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  }
  if (bytes >= 1024) {
    return `${(bytes / 1024).toFixed(1)} KB`;
  }
  return `${bytes} B`;
}

export async function zipCommand(args: string[]): Promise<number> {
  const cwd = process.cwd();
  let folder = cwd;
  let folderSet = false;
  let json = false;
  let listOnly = false;
  const options: SandboxZipOptions = { subpaths: [], excludes: [] };

  for (let i = 0; i < args.length; i += 1) {
    const raw = args[i];
    if (raw === '-h' || raw === '--help') {
      process.stdout.write(ZIP_HELP);
      return 0;
    }
    if (raw === '--json') {
      json = true;
      continue;
    }
    if (raw === '--exclude-hidden') {
      options.excludeHidden = true;
      continue;
    }
    if (raw === '--include-secrets') {
      options.includeSecrets = true;
      continue;
    }
    if (raw === '--include-ignored') {
      options.includeIgnored = true;
      continue;
    }
    if (raw === '--list') {
      listOnly = true;
      continue;
    }
    const eq = raw.startsWith('--') ? raw.indexOf('=') : -1;
    const flag = eq > 0 ? raw.slice(0, eq) : raw;
    const inline = eq > 0 ? raw.slice(eq + 1) : undefined;
    const takeValue = (): string | undefined => {
      if (inline !== undefined) {
        return inline;
      }
      const next = args[i + 1];
      if (next === undefined) {
        process.stderr.write(`quorum zip: ${flag} needs a value\n`);
        return undefined;
      }
      i += 1;
      return next;
    };

    if (flag === '-o' || flag === '--out' || flag === '--output') {
      const value = takeValue();
      if (value === undefined) {
        return 2;
      }
      options.outputPath = value;
      continue;
    }
    if (flag === '--name') {
      const value = takeValue();
      if (value === undefined) {
        return 2;
      }
      options.archiveName = value;
      continue;
    }
    if (flag === '-C' || flag === '--cwd' || flag === '--folder') {
      const value = takeValue();
      if (value === undefined) {
        return 2;
      }
      folder = resolvePath(value, cwd);
      folderSet = true;
      continue;
    }
    if (flag === '--path') {
      const value = takeValue();
      if (value === undefined) {
        return 2;
      }
      options.subpaths?.push(value);
      continue;
    }
    if (flag === '--exclude') {
      const value = takeValue();
      if (value === undefined) {
        return 2;
      }
      options.excludes?.push(value);
      continue;
    }
    if (raw.startsWith('-')) {
      process.stderr.write(`quorum zip: unknown option ${raw}\n`);
      return 2;
    }
    if (!folderSet) {
      folder = resolvePath(raw, cwd);
      folderSet = true;
    } else {
      options.subpaths?.push(raw);
    }
  }

  if (!existsSync(folder) || !statSync(folder).isDirectory()) {
    process.stderr.write(`quorum zip: folder not found: ${folder}\n`);
    return 2;
  }

  try {
    if (listOnly) {
      const entries = listSandboxExports(folder);
      if (json) {
        process.stdout.write(`${JSON.stringify(entries, null, 2)}\n`);
        return 0;
      }
      if (entries.length === 0) {
        process.stdout.write('Keine Sandbox-ZIPs unter .quorum/exports/ vorhanden.\n');
        return 0;
      }
      for (const entry of entries) {
        process.stdout.write(`${entry.name.padEnd(36)} ${formatBytesShort(entry.bytes).padStart(10)}  ${entry.path}\n`);
      }
      return 0;
    }

    const report = createSandboxZip(folder, options);
    if (json) {
      process.stdout.write(`${JSON.stringify(report, null, 2)}\n`);
      return 0;
    }
    const savedPct = report.rawBytes > 0 && report.compressedBytes <= report.rawBytes
      ? (1 - report.compressedBytes / report.rawBytes) * 100
      : 0;
    process.stdout.write(`Sandbox-ZIP erstellt: ${report.outputPath}\n`);
    process.stdout.write(
      `  Dateien: ${report.fileCount}  ·  ${formatBytesShort(report.rawBytes)} -> ${formatBytesShort(report.compressedBytes)} (${savedPct.toFixed(1)}% gespart)  ·  ${report.durationMs} ms\n`,
    );
    process.stdout.write(
      `  Schutz: ${report.skippedSymlinks} Symlinks, ${report.skippedSensitive} sensible Dateien, ${report.skippedIgnored} ignorierte Einträge übersprungen\n`,
    );
    process.stdout.write(`  SHA-256: ${report.sha256}\n`);
    return 0;
  } catch (error) {
    process.stderr.write(`quorum zip: ${error instanceof Error ? error.message : String(error)}\n`);
    return 1;
  }
}
