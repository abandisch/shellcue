// Only the browser globals tested code reaches; Node keeps its own for the rest.
const define = (name: string, value: unknown) => {
  Object.defineProperty(globalThis, name, {
    value,
    configurable: true,
    writable: true,
  });
};

const createMemoryStorage = (): Storage => {
  const items = new Map<string, string>();
  return {
    get length() {
      return items.size;
    },
    clear: () => items.clear(),
    getItem: (key) => items.get(String(key)) ?? null,
    key: (index) => [...items.keys()][index] ?? null,
    removeItem: (key) => {
      items.delete(String(key));
    },
    setItem: (key, value) => {
      items.set(String(key), String(value));
    },
  };
};

define("window", globalThis);
define(
  "document",
  Object.assign(new EventTarget(), {
    documentElement: { style: { setProperty: () => {} } },
  }),
);
// Replaces Node's own localStorage, which needs --localstorage-file.
define("localStorage", createMemoryStorage());
