import * as wrappers from "@shellcue/api-bindings-wrappers";
import { getVersionFromVersionedSpec } from "@fig/autocomplete-helpers";
import { SpecLocation } from "@shellcue/shared/internal";
import { SpecLocationSource } from "@shellcue/shared/utils";
import {
  MockInstance,
  afterEach,
  beforeEach,
  describe,
  expect,
  it,
  vi,
} from "vitest";
import { SpecFileImport } from "../src/loadHelpers";
import { importSpecFromLocation } from "../src/loadSpec";
import { tryResolveSpecToSubcommand } from "../src/tryResolveSpecToSubcommand";

vi.mock("../src/loadSpec", () => ({ importSpecFromLocation: vi.fn() }));
vi.mock("@fig/autocomplete-helpers", () => ({
  getVersionFromVersionedSpec: vi.fn(),
}));

const location: SpecLocation = {
  type: SpecLocationSource.GLOBAL,
  name: "heroku",
};
const subcommand = { name: "heroku" };

describe("loading a versioned spec runs no program", () => {
  let executeCommand: MockInstance;

  beforeEach(() => {
    executeCommand = vi.spyOn(wrappers, "executeCommand");
  });
  afterEach(() => {
    vi.restoreAllMocks();
    vi.clearAllMocks();
  });

  it("does not call the spec's getVersionCommand", async () => {
    const getVersionCommand = vi.fn().mockResolvedValue("8.0.0");
    const spec = {
      default: vi.fn().mockResolvedValue(subcommand),
      getVersionCommand,
    };
    const resolved = await tryResolveSpecToSubcommand(
      spec as unknown as SpecFileImport,
      location,
    );
    expect(resolved).toBe(subcommand);
    expect(spec.default).toHaveBeenCalledWith(undefined);
    expect(getVersionCommand).not.toHaveBeenCalled();
    expect(executeCommand).not.toHaveBeenCalled();
  });

  it("does not run `<name> --version`", async () => {
    const spec = { default: vi.fn().mockResolvedValue(subcommand) };
    await tryResolveSpecToSubcommand(
      spec as unknown as SpecFileImport,
      location,
    );
    expect(spec.default).toHaveBeenCalledWith(undefined);
    expect(executeCommand).not.toHaveBeenCalled();
  });

  it("returns a plain spec as it is", async () => {
    const spec = { default: subcommand } as unknown as SpecFileImport;
    expect(await tryResolveSpecToSubcommand(spec, location)).toBe(subcommand);
    expect(executeCommand).not.toHaveBeenCalled();
  });

  it("resolves a diff-versioned spec without a version", async () => {
    const base = { name: "heroku" };
    const versions = {};
    vi.mocked(importSpecFromLocation).mockResolvedValue({
      specFile: { default: base, versions },
    } as never);
    vi.mocked(getVersionFromVersionedSpec).mockReturnValue({
      spec: subcommand,
    } as never);
    const spec = {
      default: vi.fn().mockResolvedValue({ versionedSpecPath: "heroku/8.6.0" }),
    };
    const resolved = await tryResolveSpecToSubcommand(
      spec as unknown as SpecFileImport,
      location,
    );
    expect(resolved).toBe(subcommand);
    expect(importSpecFromLocation).toHaveBeenCalledWith({
      ...location,
      name: "heroku",
      diffVersionedFile: "8.6.0",
    });
    expect(getVersionFromVersionedSpec).toHaveBeenCalledWith(
      base,
      versions,
      undefined,
    );
    expect(executeCommand).not.toHaveBeenCalled();
  });
});
