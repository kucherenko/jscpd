import {IMapFrame, IStore, MemoryStore} from '@jscpd/core';
import {isPluginName} from '@jscpd/finder';
import {red} from 'colors/safe';

export function getStore(storeName: string | undefined, storePath?: string): IStore<IMapFrame> {
  if (storeName && !isPluginName(storeName)) {
    console.error(red(`store ${JSON.stringify(storeName)} skipped: it is not a package name`));
  } else if (storeName) {
    const packageName = '@jscpd/' + storeName + '-store';
    try {
      const store = require(packageName).default;
      return storePath ? new store(storePath) : new store();
    } catch (e) {
      console.error(red('store name ' + storeName + ' not installed.'))
    }
  }
  return new MemoryStore<IMapFrame>();
}
