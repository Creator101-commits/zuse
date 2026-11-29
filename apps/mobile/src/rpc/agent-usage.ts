import { apiBaseUrl } from "~/auth/config";
import { getAccessToken } from "~/auth/workos";

export type UsageMetrics = {
	inputTokens: number;
	outputTokens: number;
	cacheReadTokens: number;
	cacheCreationTokens: number;
	reasoningTokens: number;
	recordCount: number;
	costUsd: number | null;
	costStatus: "known" | "partial" | "unknown";
};
export type UsageRow = UsageMetrics & { key: string; label: string };
export type AgentUsage = {
	generatedAt: string;
	summary: UsageMetrics;
	partial: boolean;
	byDay: UsageRow[];
	byChat: UsageRow[];
	chatMachines: Record<string, string>;
	byModel: UsageRow[];
	byFunding?: UsageRow[];
	byMachine: UsageRow[];
	compute: { minutes: number; periodStart: number; periodEnd: number } | null;
};
export type AgentUsageScope = {
	machineId?: string;
	chatId?: string;
	since?: string;
	until?: string;
};

export async function loadCloudAgentUsage(
	scope: AgentUsageScope,
	signal: AbortSignal,
): Promise<AgentUsage> {
	const url = new URL(`${apiBaseUrl()}/v1/cloud/agent-usage`);
	for (const [name, value] of Object.entries(scope)) {
		if (value !== undefined) url.searchParams.set(name, value);
	}
	const token = await getAccessToken();
	const result = await fetch(url.toString(), {
		headers: { authorization: `Bearer ${token}` },
		signal,
	});
	if (!result.ok) throw new Error("Cloud usage unavailable");
	return result.json();
}
