// Generic fixture: no product data, framework, external service, or agent state.
const scanner = document.querySelector('#scanner');
const recent = document.querySelector('#recent');
const open = document.querySelector('#open');
const dialog = document.querySelector('#saved');
const full = document.querySelector('#full');
const storage = window.localStorage;
const wide = matchMedia('(min-width: 700px)');
let desktopLimit = 15;
const cap = () => wide.matches ? desktopLimit : 5;
let generation = 0;
let openedGeneration = 0;
let reads = 0;
let count = Number(storage.getItem('activity-units') ?? 0);
let size = Number(storage.getItem('activity-size') ?? 0);

function read(index) {
  reads++;
  return JSON.parse(storage.getItem(`activity:${index}`));
}
function row(item, index) {
  const li = document.createElement('li');
  li.dataset.event = String(index);
  li.textContent = `${item.code} × ${item.quantity}`;
  return li;
}
function draw() {
  const scroll = recent.scrollTop;
  const reachedEnd = scroll >= recent.scrollHeight - recent.clientHeight;
  const anchor = !reachedEnd && [...recent.children].find(
    row => row.offsetTop + row.offsetHeight > scroll
  );
  const offset = anchor ? anchor.offsetTop - scroll : 0;
  const first = Math.max(0, size - cap());
  recent.replaceChildren(...Array.from({ length: size - first }, (_, index) =>
    row(read(first + index), first + index)));
  const retained = anchor && [...recent.children].find(row => row.dataset.event === anchor.dataset.event);
  recent.scrollTop = reachedEnd ? recent.scrollHeight : retained ? retained.offsetTop - offset : scroll;
}
function scan(code, quantity = 1) {
  if (!code.trim() || !Number.isInteger(quantity) || quantity < 1) return;
  storage.setItem(`activity:${size}`, JSON.stringify({ code, quantity }));
  storage.setItem('activity-size', String(++size));
  generation++;
  count += quantity;
  storage.setItem('activity-units', String(count));
  draw();
}
scanner.addEventListener('keydown', event => {
  if (event.key !== 'Enter') return;
  scan(scanner.value);
  scanner.value = '';
});
open.addEventListener('click', () => {
  openedGeneration = generation;
  full.replaceChildren(...Array.from({ length: size }, (_, index) => row(read(index), index)));
  dialog.show();
});
document.querySelector('#close').addEventListener('click', () => {
  // Closing the reader after hardware scanning has resumed must not
  // pull focus back to the opener.
  const resumed = generation !== openedGeneration || document.activeElement === scanner;
  dialog.close();
  if (new URLSearchParams(location.search).has('always-restore') || !resumed) open.focus();
  else scanner.focus();
});
document.querySelector('#undo').addEventListener('click', () => {
  if (!size) return;
  const item = read(size - 1);
  storage.removeItem(`activity:${--size}`);
  storage.setItem('activity-size', String(size));
  count -= item.quantity;
  storage.setItem('activity-units', String(count));
  draw();
});
wide.addEventListener('change', draw);
draw();
window.fixture = {
  scan,
  resetReads: () => { reads = 0; },
  count: () => count,
  reads: () => reads,
  correctDesktopLimit: limit => { desktopLimit = limit; draw(); }
};
