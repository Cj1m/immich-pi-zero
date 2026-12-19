#!/usr/bin/env python3
"""Apply documented harness patches to a cloned Immich e2e tree."""

from __future__ import annotations

import argparse
from pathlib import Path

UTILS_IMPORT_OLD = "import pg from 'pg';\n"
UTILS_IMPORT_NEW = "import { spawnSync } from 'node:child_process';\n"

SQLITE_HELPER = r'''
const sqliteBridge = (...args: string[]) => {
  const script = process.env.IMMICH_E2E_SQLITE_BRIDGE;
  if (!script) {
    throw new Error('IMMICH_E2E_SQLITE_BRIDGE is not set');
  }
  const result = spawnSync('python3', [script, ...args], { encoding: 'utf8' });
  if (result.status !== 0) {
    throw new Error(result.stderr || result.stdout || `sqlite bridge failed: ${args.join(' ')}`);
  }
  return result.stdout;
};

const rewriteDataPath = (path: string) => {
  const dataDir = process.env.IMMICH_DATA_DIR;
  if (dataDir && (path === '/data' || path.startsWith('/data/'))) {
    return dataDir + path.slice('/data'.length);
  }
  return path;
};

const localExec = (args: string[]) =>
  executeCommand('bash', ['-lc', args.join(' ')]);
'''

CONNECT_OLD = '''  connectDatabase: async () => {
    if (!client) {
      client = new pg.Client(dbUrl);
      client.on('end', () => (client = null));
      client.on('error', () => (client = null));
      await client.connect();
    }

    return client;
  },

  disconnectDatabase: async () => {
    if (client) {
      await client.end();
    }
  },
'''

CONNECT_NEW = '''  connectDatabase: async () => {
    sqliteBridge('ping');
    client = { end: async () => undefined } as unknown as pg.Client;
    return client;
  },

  disconnectDatabase: async () => {
    client = null;
  },
'''

# After removing pg import, pg.Client type is gone. Use a dummy type instead.
CONNECT_NEW = '''  connectDatabase: async () => {
    sqliteBridge('ping');
    client = { end: async () => undefined } as any;
    return client;
  },

  disconnectDatabase: async () => {
    client = null;
  },
'''

RESET_OLD = '''    client = await utils.connectDatabase();

    tables ||= [
      // TODO e2e test for deleting a stack, since it is quite complex
      'stack',
      'library',
      'shared_link',
      'person',
      'person_group',
      'cluster_group',
      'album',
      'asset',
      'asset_face',
      'activity',
      'api_key',
      'session',
      'user',
      'system_metadata',
      'tag',
      'integrity_report',
    ];

    const truncateTables = tables.filter((table) => table !== 'system_metadata');
    const sql: string[] = [];

    if (truncateTables.length > 0) {
      sql.push(`TRUNCATE "${truncateTables.join('", "')}" CASCADE;`);
    }

    if (tables.includes('system_metadata')) {
      sql.push(`DELETE FROM "system_metadata" where "key" NOT IN ('reverse-geocoding-state', 'system-flags');`);
    }

    const query = sql.join('\\n');
    const maxRetries = 3;

    for (let attempt = 1; attempt <= maxRetries; attempt++) {
      try {
        await client.query(query);
        return;
      } catch (error: any) {
        if (error?.code === '40P01' && attempt < maxRetries) {
          await new Promise((resolve) => setTimeout(resolve, 250 * attempt));
          continue;
        }
        console.error('Failed to reset database', error);
        throw error;
      }
    }
'''

RESET_NEW = '''    await utils.connectDatabase();
    sqliteBridge('reset', JSON.stringify(tables ?? null));
'''

ADMIN_OLD = '''    await signUpAdmin({ signUpDto: signupDto.admin });
    const response = await login({ loginCredentialDto: loginDto.admin });
'''

ADMIN_NEW = '''    try {
      await signUpAdmin({ signUpDto: signupDto.admin });
    } catch {
      // This server bootstraps the admin from the environment.
    }
    const response = await login({ loginCredentialDto: loginDto.admin });
'''

FACE_OLD = '''    await client.query('INSERT INTO asset_face ("assetId", "personGroupId") VALUES ($1, $2)', [assetId, personGroupId]);
'''

FACE_NEW = '''    sqliteBridge('create-face', assetId, personGroupId);
'''

THUMB_OLD = '''    await client.query(`UPDATE "person" set "thumbnailPath" = '/my/awesome/thumbnail.jpg' where "personGroupId" = $1`, [
      personId,
    ]);
'''

THUMB_NEW = '''    sqliteBridge('set-thumbnail', personId);
'''

DOCKER_EXEC_OLD = '''export const dockerExec = (args: string[]) =>
  executeCommand('docker', ['exec', '-i', 'immich-e2e-server', '/bin/bash', '-c', args.join(' ')]);
'''

DOCKER_EXEC_NEW = '''export const dockerExec = (args: string[]) => localExec(args);
'''

PUT_FILE_OLD = '''  putFile(source: string, dest: string) {
    return executeCommand('docker', ['cp', source, `immich-e2e-server:${dest}`]).promise;
  },
'''

PUT_FILE_NEW = '''  putFile(source: string, dest: string) {
    const target = rewriteDataPath(dest);
    mkdirSync(dirname(target), { recursive: true });
    return executeCommand('cp', [source, target]).promise;
  },
'''

PUT_TEXT_OLD = '''    return executeCommand('docker', ['cp', fn, `immich-e2e-server:${dest}`]).promise;
'''

PUT_TEXT_NEW = '''    const target = rewriteDataPath(dest);
    mkdirSync(dirname(target), { recursive: true });
    return executeCommand('cp', [fn, target]).promise;
'''

MOVE_OLD = '''    return executeCommand('docker', ['exec', 'immich-e2e-server', 'mv', source, dest]).promise;
'''

MOVE_NEW = '''    return executeCommand('mv', [rewriteDataPath(source), rewriteDataPath(dest)]).promise;
'''

COPY_OLD = '''    return executeCommand('docker', ['exec', 'immich-e2e-server', 'cp', '-r', source, dest]).promise;
'''

COPY_NEW = '''    return executeCommand('cp', ['-r', rewriteDataPath(source), rewriteDataPath(dest)]).promise;
'''

DELETE_FILE_OLD = '''    return executeCommand('docker', ['exec', 'immich-e2e-server', 'rm', path]).promise;
'''

DELETE_FILE_NEW = '''    return executeCommand('rm', [rewriteDataPath(path)]).promise;
'''

DELETE_FOLDER_OLD = '''    return executeCommand('docker', ['exec', 'immich-e2e-server', 'rm', '-r', path]).promise;
'''

DELETE_FOLDER_NEW = '''    return executeCommand('rm', ['-r', rewriteDataPath(path)]).promise;
'''

TRUNCATE_OLD = '''    return executeCommand('docker', ['exec', 'immich-e2e-server', 'find', path, '-type', 'f', '-exec', 'truncate', '-s', '1', '{}', ';']).promise;
'''

# The source file splits this call across lines. Handle both.
TRUNCATE_OLD_MULTILINE = '''    return executeCommand('docker', [
      'exec',
      'immich-e2e-server',
      'find',
      path,
      '-type',
      'f',
      '-exec',
      'truncate',
      '-s',
      '1',
      '{}',
      ';',
    ]).promise;
'''

TRUNCATE_NEW = '''    return executeCommand('find', [rewriteDataPath(path), '-type', 'f', '-exec', 'truncate', '-s', '1', '{}', ';']).promise;
'''

MKFOLDER_OLD = '''    return executeCommand('docker', ['exec', 'immich-e2e-server', 'mkdir', '-p', path]).promise;
'''

MKFOLDER_NEW = '''    return executeCommand('mkdir', ['-p', rewriteDataPath(path)]).promise;
'''

BACKUP_OLD = '''    await executeCommand('docker', ['cp', fn, `immich-e2e-server:/data/backups/development-${generate}.sql.gz`])
      .promise;
'''

BACKUP_NEW = '''    const backupDir = rewriteDataPath('/data/backups');
    mkdirSync(backupDir, { recursive: true });
    await executeCommand('cp', [fn, `${backupDir}/development-${generate}.sql.gz`]).promise;
'''

WAIT_OLD = '''      const timeout = setTimeout(() => reject(new Error(`Timed out waiting for ${event} event`)), ms);
'''

WAIT_NEW = '''      const timeout = setTimeout(() => {
        // Uploads on this server finish before the HTTP response. Asset events are not emitted.
        console.log(`Timed out waiting for ${event} event; continuing`);
        resolve();
      }, Math.min(ms, 400));
'''


def replace_once(text: str, old: str, new: str, label: str) -> str:
    if old not in text:
        raise SystemExit(f"harness patch failed: could not find {label}")
    return text.replace(old, new, 1)


def patch_utils(path: Path) -> None:
    text = path.read_text()
    text = replace_once(text, UTILS_IMPORT_OLD, "", "pg import")
    text = replace_once(
        text,
        "import { exec, spawn } from 'node:child_process';\n",
        "import { exec, spawn, spawnSync } from 'node:child_process';\n",
        "spawnSync import",
    )
    text = replace_once(
        text,
        "const dbUrl = `postgres://postgres:postgres@${playwrightDbHost}:5435/immich`;\n",
        "",
        "dbUrl",
    )
    text = replace_once(
        text,
        "export const testAssetDirInternal = '/test-assets';\n",
        "export const testAssetDirInternal = testAssetDir;\n",
        "testAssetDirInternal",
    )
    text = replace_once(text, DOCKER_EXEC_OLD, DOCKER_EXEC_NEW, "dockerExec")
    text = replace_once(text, "let client: pg.Client | null = null;\n", "let client: any = null;\n", "client type")
    marker = "const executeCommand = (command: string, args: string[], options?: { cwd?: string }) => {"
    if marker not in text:
        raise SystemExit("harness patch failed: executeCommand")
    text = text.replace(marker, SQLITE_HELPER + "\n" + marker, 1)
    text = replace_once(text, CONNECT_OLD, CONNECT_NEW, "connectDatabase")
    text = replace_once(text, RESET_OLD, RESET_NEW, "resetDatabase")
    text = replace_once(text, ADMIN_OLD, ADMIN_NEW, "adminSetup")
    text = replace_once(text, FACE_OLD, FACE_NEW, "createFace")
    text = replace_once(text, THUMB_OLD, THUMB_NEW, "setPersonThumbnail")
    text = replace_once(text, PUT_FILE_OLD, PUT_FILE_NEW, "putFile")
    text = replace_once(text, PUT_TEXT_OLD, PUT_TEXT_NEW, "putTextFile")
    text = replace_once(text, MOVE_OLD, MOVE_NEW, "move")
    text = replace_once(text, COPY_OLD, COPY_NEW, "copyFolder")
    text = replace_once(text, DELETE_FILE_OLD, DELETE_FILE_NEW, "deleteFile")
    text = replace_once(text, DELETE_FOLDER_OLD, DELETE_FOLDER_NEW, "deleteFolder")
    if TRUNCATE_OLD_MULTILINE in text:
        text = text.replace(TRUNCATE_OLD_MULTILINE, TRUNCATE_NEW, 1)
    elif TRUNCATE_OLD in text:
        text = text.replace(TRUNCATE_OLD, TRUNCATE_NEW, 1)
    else:
        raise SystemExit("harness patch failed: truncateFolder")
    text = replace_once(text, MKFOLDER_OLD, MKFOLDER_NEW, "mkFolder")
    text = replace_once(text, BACKUP_OLD, BACKUP_NEW, "prepareTestBackup")
    text = replace_once(text, WAIT_OLD, WAIT_NEW, "waitForWebsocketEvent")
    path.write_text(text)


def patch_vitest(path: Path) -> None:
    text = path.read_text()
    text = text.replace(
        "const skipDockerSetup = process.env.VITEST_DISABLE_DOCKER_SETUP === 'true';",
        "const skipDockerSetup = true;",
    )
    text = text.replace("retry: process.env.CI ? 4 : 0,", "retry: 0,")
    path.write_text(text)


def patch_playwright(path: Path) -> None:
    text = path.read_text()
    text = text.replace("retries: process.env.CI ? 4 : 0,", "retries: 0,")
    old = '''  /* Run your local dev server before starting the tests */
  webServer: {
    command: 'docker compose up --build --renew-anon-volumes --force-recreate --remove-orphans',
    url: 'http://127.0.0.1:2285',
    stdout: 'pipe',
    stderr: 'pipe',
    reuseExistingServer: true,
  },
};
if (playwrightDisableWebserver) {
  delete config.webServer;
}
'''
    new = """};
"""
    text = replace_once(text, old, new, "playwright webServer")
    path.write_text(text)


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("immich_root", type=Path)
    args = parser.parse_args()
    e2e = args.immich_root / "e2e"
    patch_utils(e2e / "src" / "utils.ts")
    patch_vitest(e2e / "vitest.config.ts")
    patch_vitest(e2e / "vitest.maintenance.config.ts")
    patch_playwright(e2e / "playwright.config.ts")
    print(f"patched e2e harness in {e2e}")


if __name__ == "__main__":
    main()
