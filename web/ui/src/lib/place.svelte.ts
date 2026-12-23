import { goto } from '$app/navigation';
import { page } from '$app/state';
import { readAddress, withRecord, withServer } from './address';

/** Where the reader is: the page's own address and what is open beside it. */
class Place {
  #now = $derived(readAddress(page.url.hash));
  path = $derived(this.#now.path);
  record = $derived(this.#now.record);
  server = $derived(this.#now.server);

  /** The address of a record in the panel of the current page. */
  recordHref = (id: string) => withRecord(this.path, id);
  openRecord = (id: string) => goto(withRecord(this.path, id), { reset: false });
  /** The address of the server's status in the panel of the current page. */
  serverHref = $derived(withServer(this.path));
  openServer = () => goto(withServer(this.path), { reset: false });
  closePanel = () => goto(withRecord(this.path, null), { reset: false });
}
export const place = new Place();
