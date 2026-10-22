import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { invoke } from "@tauri-apps/api/core";
import { vi } from "vitest";
import { LinksView } from "./Links";
import { emptyServer } from "../lib/serverDefaults";
import { useConfig } from "../store/config";
import { setLocale } from "../i18n";
import type { ConfigView } from "../types/generated/ConfigView";
import type { Link as ServerHubLink } from "../types/generated/Link";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/plugin-opener", () => ({ openUrl: vi.fn(async () => undefined) }));

describe("general and assigned link lifecycle", () => {
  let persisted: ConfigView;

  beforeEach(() => {
    vi.clearAllMocks();
    setLocale("en");
    const server = { ...emptyServer(), id: "pi", name: "Raspberry Pi", user: "jo", links: [] };
    persisted = {
      config: { version: 1, settings: { language: "en" }, servers: [server], links: [] },
      error: null,
      path: "/tmp/config.yaml",
      secrets: [],
    } as unknown as ConfigView;
    useConfig.getState().set(persisted);
    vi.mocked(invoke).mockImplementation(async (command: string, args) => {
      if (command === "get_config") return persisted;
      if (command === "upsert_link") {
        const { link, serverId, previous } = args as {
          link: ServerHubLink;
          serverId: string | null;
          previous: { server_id: string | null; index: number; expected: ServerHubLink } | null;
        };
        const config = structuredClone(persisted.config);
        if (previous) {
          const source = previous.server_id
            ? config.servers.find((server) => server.id === previous.server_id)?.links
            : config.links;
          if (
            !source ||
            JSON.stringify(source[previous.index]) !== JSON.stringify(previous.expected)
          ) {
            throw { kind: "invalid_input", message: "The link changed elsewhere." };
          }
          source.splice(previous.index, 1);
        }
        if (serverId) config.servers.find((server) => server.id === serverId)?.links.push(link);
        else config.links.push(link);
        persisted = { ...persisted, config };
        return persisted;
      }
      return undefined;
    });
  });

  afterEach(() => setLocale("en"));

  it("creates a general link, reloads it, assigns it to a server, then makes it general again", async () => {
    const user = userEvent.setup();
    const { unmount } = render(<LinksView />);
    await user.click(screen.getByRole("button", { name: "Add link" }));
    await user.type(screen.getByLabelText("Name"), "Documentation");
    await user.type(screen.getByLabelText("URL"), "https://docs.example.test");
    expect(screen.getByLabelText("Server assignment (optional)")).toHaveValue("");
    await user.click(screen.getByRole("button", { name: "Save" }));

    await waitFor(() =>
      expect(persisted.config.links).toEqual([
        {
          name: "Documentation",
          icon: null,
          url: "https://docs.example.test",
          lan_url: null,
          public_url: null,
        },
      ]),
    );
    expect(invoke).toHaveBeenCalledWith(
      "upsert_link",
      expect.objectContaining({ serverId: null, previous: null }),
    );

    unmount();
    await useConfig.getState().load();
    expect(vi.mocked(invoke).mock.calls.some(([command]) => command === "get_config")).toBe(true);
    render(<LinksView />);
    expect(await screen.findByText("Documentation")).toBeInTheDocument();
    expect(screen.getAllByText("General (no server)").length).toBeGreaterThan(0);

    await user.click(screen.getByRole("button", { name: "Edit Documentation" }));
    await user.selectOptions(screen.getByLabelText("Server assignment (optional)"), "pi");
    await user.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => expect(persisted.config.links).toHaveLength(0));
    expect(persisted.config.servers[0]?.links[0]?.name).toBe("Documentation");
    expect(invoke).toHaveBeenLastCalledWith(
      "upsert_link",
      expect.objectContaining({
        serverId: "pi",
        previous: expect.objectContaining({ server_id: null, index: 0 }),
      }),
    );

    await user.click(screen.getByRole("button", { name: "Edit Documentation" }));
    await user.selectOptions(screen.getByLabelText("Server assignment (optional)"), "");
    await user.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => expect(persisted.config.servers[0]?.links).toHaveLength(0));
    expect(persisted.config.links[0]?.name).toBe("Documentation");
    expect(invoke).toHaveBeenLastCalledWith(
      "upsert_link",
      expect.objectContaining({
        serverId: null,
        previous: expect.objectContaining({ server_id: "pi", index: 0 }),
      }),
    );
  });
});
