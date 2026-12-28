/**
 * Whether `name` can be the `<name>` of an npm package such as
 * `@jscpd/<name>-reporter`. The names come from the config file of the scanned
 * repository, and with a path in one `require` would run a file from there.
 */
export function isPluginName(name: unknown): name is string {
  return typeof name === 'string' && /^[a-z0-9][a-z0-9._-]*$/i.test(name);
}
