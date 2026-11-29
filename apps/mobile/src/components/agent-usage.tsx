import { useAtomValue } from "@effect/atom-react";
import { useEffect, useState } from "react";
import { ActivityIndicator, Modal, Pressable, ScrollView, Text, View } from "react-native";
import { type AgentUsage, type AgentUsageScope, type UsageMetrics, type UsageRow, loadCloudAgentUsage } from "~/rpc/agent-usage";
import { authAccountAtom } from "~/store/auth";

const cost = (value: number | null) => value === null ? "Cost unavailable"
	: value > 0 && value < 0.01 ? "<$0.01"
	: new Intl.NumberFormat(undefined, { style: "currency", currency: "USD" }).format(value);

function tokens(summary: UsageMetrics) {
	return new Intl.NumberFormat(undefined, { notation: "compact" }).format(
		summary.inputTokens + summary.outputTokens + summary.cacheReadTokens
			+ summary.cacheCreationTokens + summary.reasoningTokens,
	);
}

export function useCloudAgentUsage(scope: AgentUsageScope | null, refresh?: unknown) {
	const account = useAtomValue(authAccountAtom)?.id;
	const serialized = scope ? JSON.stringify(scope) : null;
	const key = JSON.stringify([account, serialized]);
	const [settled, setSettled] = useState<{ key: string; value: AgentUsage | null } | null>(null);
	useEffect(() => {
		if (!account || serialized === null) return;
		const controller = new AbortController();
		const save = (value: AgentUsage | null) => {
			if (!controller.signal.aborted) setSettled({ key, value });
		};
		void loadCloudAgentUsage(JSON.parse(serialized), controller.signal).then(save, () => save(null));
		return () => controller.abort();
	}, [account, key, serialized, refresh]);
	const report = settled?.key === key ? settled.value : null;
	return { report, loading: !!account && serialized !== null && settled?.key !== key };
}

export function UsageDetails({ report, loading }: { report: AgentUsage | null; loading: boolean }) {
	if (loading) return <ActivityIndicator accessibilityLabel="Loading usage" />;
	if (!report) return <Text className="text-muted-foreground">Usage unavailable</Text>;
	return <View className="gap-2">
		<Text className="text-xl font-medium text-foreground">
			{report.summary.recordCount ? cost(report.summary.costUsd) : report.partial ? "Usage unavailable" : "No recorded usage"}
		</Text>
		{report.summary.recordCount > 0 && <Text className="text-muted-foreground">Estimated model cost · {tokens(report.summary)} tokens</Text>}
		{report.byFunding?.map(row => <Text key={row.key} className="text-muted-foreground">{row.label} · {cost(row.costUsd)}</Text>)}
		{(report.partial || report.summary.costStatus === "partial") && <Text className="text-muted-foreground">Partial estimate</Text>}
		{report.compute && <>
			<Text className="text-foreground">Machine minutes this billing period · {report.compute.minutes.toLocaleString()}</Text>
			<Text className="text-muted-foreground">{new Date(report.compute.periodStart).toLocaleDateString()} – {new Date(report.compute.periodEnd).toLocaleDateString()}</Text>
		</>}
	</View>;
}

export function UsageRows({ rows, select }: { rows: UsageRow[]; select?: (row: UsageRow) => void }) {
	return <View className="gap-2">
		{rows.map((row, index) => <Pressable key={`${row.key}:${index}`} disabled={!select} onPress={() => select?.(row)} className="flex-row items-center gap-2 py-2">
			<Text numberOfLines={1} className="flex-1 text-foreground">{row.label}</Text>
			<Text className="text-muted-foreground">{tokens(row)}</Text>
			<Text className="text-foreground">{cost(row.costUsd)}</Text>
		</Pressable>)}
	</View>;
}

export function AgentUsageButton({ machineId, chatId, activity }: { machineId: string; chatId?: string; activity?: unknown }) {
	const [open, setOpen] = useState(false);
	const [machine, setMachine] = useState(false);
	const read = useCloudAgentUsage({ machineId, chatId: machine ? undefined : chatId }, JSON.stringify([open, activity]));
	const label = read.report?.summary.costUsd == null ? "Usage" : cost(read.report.summary.costUsd);
	return <>
		<Pressable accessibilityRole="button" accessibilityLabel="Estimated model cost" onPress={() => setOpen(true)} className="px-2 py-2">
			<Text className="text-sm text-muted-foreground">{label}</Text>
		</Pressable>
		<Modal visible={open} presentationStyle="pageSheet" animationType="slide" onRequestClose={() => { setOpen(false); setMachine(false); }}>
			<ScrollView className="flex-1 bg-background" contentContainerClassName="gap-4 p-5">
				<View className="flex-row items-center justify-between">
					<Text className="text-lg font-medium text-foreground">{machine || !chatId ? "Machine usage" : "Chat usage"}</Text>
					<Pressable accessibilityRole="button" onPress={() => { setOpen(false); setMachine(false); }}><Text className="text-foreground">Done</Text></Pressable>
				</View>
				<UsageDetails {...read} />
				{read.report && <UsageRows rows={machine || !chatId ? read.report.byChat : read.report.byModel} />}
				{chatId && <Pressable accessibilityRole="button" onPress={() => setMachine(!machine)}>
					<Text className="text-foreground">{machine ? "Chat usage" : "Machine usage"}</Text>
				</Pressable>}
			</ScrollView>
		</Modal>
	</>;
}

function DailyCost({ rows, select }: { rows: UsageRow[]; select: (day: string) => void }) {
	const last = rows.slice(-30);
	const peak = Math.max(0.01, ...last.map(row => row.costUsd ?? 0));
	return <View className="gap-2">
		<Text className="text-sm text-foreground">Daily estimated model cost</Text>
		<View className="h-20 flex-row items-end gap-1">
			{last.map(row => <Pressable key={row.key} accessibilityRole="button"
				accessibilityLabel={`${row.label}, ${cost(row.costUsd)}`} onPress={() => select(row.key)}
				className="min-w-0 flex-1 rounded-t bg-accent" style={{ height: Math.max(2, (row.costUsd ?? 0) / peak * 72) }} />)}
		</View>
	</View>;
}

export function CloudUsageReport({ refresh }: { refresh: number }) {
	const [days, setDays] = useState(7);
	const [tab, setTab] = useState<"Machine" | "Chat" | "Model">("Chat");
	const [machineId, setMachine] = useState<string>();
	const [chatId, setChat] = useState<string>();
	const [since, setSince] = useState(() => new Date(Date.now() - 7 * 86_400_000).toISOString());
	const [day, setDay] = useState<string>();
	const selected = day ? new Date(`${day}T00:00:00Z`) : null;
	const read = useCloudAgentUsage({
		since: selected?.toISOString() ?? since,
		until: selected ? new Date(selected.getTime() + 86_400_000).toISOString() : undefined,
		machineId, chatId,
	}, refresh);
	const rows = read.report ? tab === "Machine" ? read.report.byMachine : tab === "Chat" ? read.report.byChat : read.report.byModel : [];
	return <View className="gap-4">
		<View className="flex-row gap-4">
			{[7, 30, 90].map(value => <Pressable key={value} accessibilityRole="button" accessibilityState={{ selected: days === value }} onPress={() => {
				setDays(value);
				setDay(undefined);
				setSince(new Date(Date.now() - value * 86_400_000).toISOString());
			}}><Text className={days === value ? "text-foreground" : "text-muted-foreground"}>{value} days</Text></Pressable>)}
		</View>
		{machineId && <Pressable accessibilityRole="button" onPress={() => { setMachine(undefined); setChat(undefined); }}>
			<Text className="text-foreground">All cloud machines</Text>
		</Pressable>}
		<UsageDetails {...read} />
		{day && <Pressable accessibilityRole="button" onPress={() => setDay(undefined)}>
			<Text className="text-foreground">{day} · Clear day</Text>
		</Pressable>}
		{read.report && read.report.byDay.length > 0 && <DailyCost rows={read.report.byDay} select={setDay} />}
		<View className="flex-row gap-4">
			{(["Chat", "Machine", "Model"] as const).map(value => <Pressable key={value} accessibilityRole="button" accessibilityState={{ selected: tab === value }} onPress={() => setTab(value)}>
				<Text className={tab === value ? "text-foreground" : "text-muted-foreground"}>{value}</Text>
			</Pressable>)}
		</View>
		<UsageRows rows={rows} select={tab === "Machine" ? row => {
			setMachine(row.key); setChat(undefined); setTab("Chat");
		} : tab === "Chat" && !chatId ? row => { setMachine(read.report?.chatMachines[row.key]); setChat(row.key); setTab("Model"); } : undefined} />
	</View>;
}
