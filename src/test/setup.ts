import "@testing-library/jest-dom/vitest";
import { vi } from "vitest";

// The Tauri runtime is not available in jsdom; tests mock IPC explicitly.
vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn(async () => () => undefined) }));
