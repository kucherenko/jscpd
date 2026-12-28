import {closeSync, fchmodSync, lstatSync, openSync, renameSync, unlinkSync, writeFileSync} from 'fs';
import {dirname, join} from 'path';

/**
 * Write a file through a new temporary file renamed into place.
 *
 * A scanned repository can commit a link where jscpd writes, so a link at
 * `path` is replaced, never followed: its target may be a file git or a shell
 * runs. The `wx` flag refuses a temporary name that is taken, by a link too.
 * The new file has the permissions of the file it replaces from the start, so
 * a private report stays private.
 */
export function replaceFileSync(path: string, content: string): void {
  const old = lstatSync(path, {throwIfNoEntry: false});
  const mode = old?.isFile() ? old.mode & 0o777 : undefined;
  const [temporary, fd] = openTemporary(dirname(path), mode);
  try {
    try {
      if (mode !== undefined) {
        fchmodSync(fd, mode);
      }
      writeFileSync(fd, content);
    } finally {
      closeSync(fd);
    }
    renameSync(temporary, path);
  } catch (e) {
    unlinkSync(temporary);
    throw e;
  }
}

function openTemporary(dir: string, mode?: number): [string, number] {
  for (let attempt = 0; ; attempt++) {
    const temporary = join(dir, `.jscpd-${process.pid}-${attempt}.tmp`);
    try {
      return [temporary, openSync(temporary, 'wx', mode)];
    } catch (e) {
      if ((e as NodeJS.ErrnoException).code !== 'EEXIST' || attempt >= 1000) {
        throw e;
      }
    }
  }
}
