# Import by hand

For a depot that was offline at night, start the import yourself.

The importer keeps a ledger of every parcel it has seen. When a depot sends
the same manifest twice, the second copy is matched against the ledger and only
the parcels that changed are written. A parcel without a barcode is parked in
the review queue, where a clerk can attach one by hand or send it back to the
depot. Nothing in the queue is billed until a clerk has looked at it, and the
queue is emptied every Friday evening after the last lorry has left the yard.

The script is the one the scheduler runs:

```js
import { openLedger, readManifest } from "parcel-importer";

export async function importManifest(file, depot) {
  const ledger = await openLedger(depot);
  const parked = [];
  for (const parcel of await readManifest(file)) {
    if (!parcel.barcode) {
      parked.push(parcel.reference);
      continue;
    }
    const known = ledger.find(parcel.barcode);
    if (!known || known.weight !== parcel.weight) {
      ledger.write(parcel.barcode, parcel);
    }
  }
  await ledger.close();
  return parked;
}
```

Check the returned references against the paper list.
