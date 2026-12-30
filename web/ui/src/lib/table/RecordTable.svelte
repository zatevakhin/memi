<script lang="ts">
  import { untrack } from 'svelte';
  import { to } from '../address';
  import Icon from '../parts/Icon.svelte';
  import Mark from '../parts/Mark.svelte';
  import PrivacyLabel from '../parts/PrivacyLabel.svelte';
  import Note from '../parts/Note.svelte';
  import RecordLine from '../parts/RecordLine.svelte';
  import Select from '../parts/Select.svelte';
  import When from '../parts/When.svelte';
  import { place } from '../place.svelte';
  import { names } from '../store.svelte';
  import { keyName, named, valueText } from '../title';
  import type { Memory, TypeDef } from '../types';
  import { arranged, cellOf, columnsOf, fitting, isTitle, shared, titleNeeds, type Column } from './columns';
  // Records as rows, their fields as columns. On a phone each record is a line of text instead.
  type Sort = { field: string; direction: 'asc' | 'desc' };
  type Props = {
    label: string; records: Memory[]; type?: TypeDef; called?: [string, string | null][];
    /** The columns in their order, or the fields to choose from. */
    columns: string[]; fixed?: boolean; used?: Record<string, number>;
    /** With `onsort` the headings sort, and a last column says when a record changed. */
    sort?: Sort; onsort?: (sort: Sort | undefined) => void;
  };
  let { label, records, type, called = [], columns: wanted, fixed = false, used, sort, onsort }: Props = $props();

  const names_ = $derived(new Map(called));
  const titleOf = (record: Memory) => names.title(named(record)).title;
  let width = $state(0);
  const narrow = $derived(width > 0 && width < 640);
  const FIRST = 280;
  const CHANGED = 104;

  // Widths and order are kept while rows come and go, or the table would shift under the reader.
  let kept = $state.raw<Column[]>([]);
  let first = $state.raw(0);
  $effect.pre(() => {
    const [now, some] = [wanted.join(), records.length > 0];
    untrack(() => {
      const known = new Map(kept.map((column) => [column.name, column]));
      if (some && (!kept.length || now.split(',').some((name) => name && !known.has(name)) || kept.some((column) => !wanted.includes(column.name)))) {
        const order = fixed ? wanted : arranged(wanted, records, type, used);
        kept = columnsOf(order, records, type).map((column) => known.get(column.name) ?? column);
        first ||= titleNeeds(records.map(titleOf));
      }
    });
  });
  /** The field the records are called by needs no second column, as long as it says the same. */
  const own = $derived(kept.find((column) => records.length && records.every((record) => isTitle(record, column.name, titleOf(record), column.def)))?.name);
  const columns = $derived(kept.filter((column) => column.name !== own));
  /** Only a table that needs it leaves the measure of the other pages. */
  const wide = $derived(columns.reduce((sum, column) => sum + column.width, FIRST + (onsort ? CHANGED : 0)) > 1112);
  let all = $state(false);
  const fits = $derived(fitting(columns, width - FIRST - (onsort ? CHANGED : 0)));
  const shown = $derived(all ? columns : columns.slice(0, fits));
  const total = $derived(shown.reduce((sum, column) => sum + column.width, 0) + FIRST + (onsort ? CHANGED : 0));

  const widths = $derived(shared(shown, width - total, first - FIRST));

  const turn = (field: string) => onsort?.(sort?.field !== field ? { field, direction: 'asc' } : sort.direction === 'asc' ? { field, direction: 'desc' } : undefined);
  const lineOf = (record: Memory) => columns.flatMap(({ name, def }) => {
    const cell = cellOf(record, name, def);
    if (cell.says === 'nothing') return [];
    return [cell.says === 'value' ? `${name} ${def?.type === 'entity' ? names_.get(String(cell.value)) || keyName(String(cell.value)) : valueText(cell.value, def)}` : `${name} ${cell.says === 'missing' ? 'missing' : 'not accepted'}`];
  }).join(' \u00b7 ');
</script>

{#snippet head(name: string, text: string, def?: { description?: string })}
  {#if onsort}
    <button class={{ sorted: sort?.field === name }} title={def?.description} onclick={() => turn(name)}><span class="trunc">{text}</span>{#if sort?.field === name}<span class={['way', sort.direction]}><Icon name="down" size={13} /></span>{/if}</button>
  {:else}<span class="trunc plain" title={def?.description}>{text}</span>{/if}
{/snippet}

<div class={['table', { wide }]} bind:clientWidth={width}>
  {#if narrow}
    {#if onsort}
      <div class="sort small"><span class="quiet">Sorted by</span>
        <Select label="Sorted by" value={sort ? `${sort.field} ${sort.direction}` : 'changed'} onchange={(next) => { const [field, direction] = next.split(' '); onsort(direction ? { field, direction: direction as Sort['direction'] } : undefined); }}
          options={[{ value: 'changed', title: 'newest change' }, ...kept.flatMap(({ name }) => [{ value: `${name} asc`, title: `${name}, first to last` }, { value: `${name} desc`, title: `${name}, last to first` }])]} />
      </div>
    {/if}
    <div class="lines">{#each records as record (record.id)}<RecordLine {record} leave={['type', 'scope']} says={lineOf(record)} time={Boolean(onsort)} />{/each}</div>
  {:else if width}
    <div class={{ scrolls: total > width }}>
      <table style:min-width="{Math.min(total, all ? total : width)}px" aria-label={label}>
        <colgroup><col />{#each shown as column, at (column.name)}<col style:width="{widths[at]}px" />{/each}{#if onsort}<col style:width="{CHANGED}px" />{/if}</colgroup>
        <thead><tr>
          <th aria-sort={own && sort?.field === own ? (sort.direction === 'asc' ? 'ascending' : 'descending') : undefined}>{#if own}{@render head(own, own, type?.fields[own])}{:else}<span class="plain">{type?.name ?? 'Record'}</span>{/if}</th>
          {#each shown as { name, def } (name)}<th aria-sort={sort?.field === name ? (sort.direction === 'asc' ? 'ascending' : 'descending') : undefined}>{@render head(name, name, def)}</th>{/each}
          {#if onsort}<th class="end" aria-sort={sort ? undefined : 'descending'}><button class={{ sorted: !sort }} onclick={() => onsort(undefined)}>Changed{#if !sort}<span class="way desc"><Icon name="down" size={13} /></span>{/if}</button></th>{/if}
        </tr></thead>
        <tbody>
          {#each records as record (record.id)}
            <tr class={{ here: place.record === record.id }}>
              <th scope="row"><a class="open" href={place.recordHref(record.id)} data-sveltekit-reset="false">{#if !type}<Mark name={record.type ?? record.kind} />{/if}<span class="text">{titleOf(record)}</span><PrivacyLabel scope={record.scope} /></a></th>
              {#each shown as { name, def } (name)}
                {const cell = $derived(cellOf(record, name, def))}
                <td class={{ number: def?.type === 'integer' || def?.type === 'number' }}>
                  {#if cell.says === 'nothing'}<span class="nothing" title="Not set"><span aria-hidden="true">&ndash;</span><span class="unseen">not set</span></span>
                  {:else if cell.says === 'missing'}<Note tone="warn">Missing</Note>
                  {:else if cell.says === 'rejected'}<Note tone="warn"><span class="text" title={cell.value}>{cell.value}</span><span class="quiet small">not accepted</span></Note>
                  {:else if def?.type === 'entity'}<a class="entity text" href={to.entity(String(cell.value))}>{names_.get(String(cell.value)) || keyName(String(cell.value))}</a>
                  {:else}<span class="text" title={typeof cell.value === 'string' && cell.value.length > 40 ? cell.value.slice(0, 600) : undefined}>{valueText(cell.value, def)}</span>{/if}
                </td>
              {/each}
              {#if onsort}<td class="end quiet"><When at={record.updated_at} /></td>{/if}
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
    {#if columns.length > fits}<p class="more"><button class="btn link" onclick={() => { all = !all; }}>{all ? 'Only the columns that fit' : `${columns.length - fits} more ${columns.length - fits === 1 ? 'column' : 'columns'}: ${columns.slice(fits).map((column) => column.name).join(', ')}`}</button></p>{/if}
  {/if}
</div>

<style>
  .table { margin: 0 -12px; }
  .scrolls { overflow-x: auto; }
  table { width: 100%; table-layout: fixed; border-collapse: collapse; font-size: 13.5px; }
  th, td { padding: 8px 12px 8px 0; text-align: left; vertical-align: top; font-weight: 400; }
  th:first-child { padding-left: 12px; }
  thead th { padding-block: 0; height: 34px; vertical-align: middle; font-size: 12.5px; color: var(--muted); border-bottom: 1px solid var(--border-strong); }
  div:not(.scrolls) > table thead th { position: sticky; top: var(--top); z-index: 2; background: var(--bg); box-shadow: 0 1px 0 var(--border-strong); }
  thead button { display: flex; align-items: center; gap: 4px; max-width: 100%; height: 32px; padding: 0; border: 0; background: none; color: inherit; }
  thead button:hover, .sorted { color: var(--text); }
  .plain { display: block; }
  .way.asc { transform: rotate(180deg); }
  tbody tr { position: relative; border-bottom: 1px solid var(--border); }
  tbody tr:hover, .here { background: var(--hover); }
  /* The whole row opens the record; links to entities stay above it. */
  .open { display: flex; gap: 8px; color: var(--text); font-weight: 500; }
  .open::after { content: ''; position: absolute; inset: 0; }
  .open:hover { text-decoration: none; }
  .open:focus-visible { outline: none; }
  .open:focus-visible::after { outline: 2px solid var(--accent); outline-offset: -2px; }
  .entity { position: relative; z-index: 1; }
  .text { display: -webkit-box; -webkit-line-clamp: 2; line-clamp: 2; -webkit-box-orient: vertical; overflow: hidden; overflow-wrap: anywhere; }
  .nothing { color: var(--muted); }
  .number { font-variant-numeric: tabular-nums; }
  .end { text-align: right; font-size: 12.5px; }
  .end button { margin-left: auto; }
  th.end, td.end { padding-right: 12px; }
  .more { margin: 10px 12px 0; }
  .more button { white-space: normal; text-align: left; font-size: 13px; }
  .sort { display: flex; align-items: center; gap: 8px; margin: 4px 12px 8px; }
</style>
