// App updates from the Tasks server (src-tauri/src/updates.rs). Each time the app
// opens or comes back to the front, it asks the server for a newer build and, if
// there is one, asks the user. "Later" only lasts until the next time.
// Windows downloads and restarts into it. Android hands the download to its
// DownloadManager; the user taps the finished download's notification to install.
import { errorDetail } from '$lib/api';
import { confirmDialog } from '$lib/stores/confirm';
import { toast } from '$lib/stores/toast';
import { isTauri } from './platform';
import { call } from './tauriClient';
import { isDesktop } from './widgets';

interface UpdateInfo {
	current: string;
	version: string;
	size: number;
}

// One question or download at a time.
let busy = false;
// Android: the version already handed to DownloadManager, so coming back from
// the notification doesn't ask again before it's installed.
let downloaded: string | null = null;

function megabytes(bytes: number): string {
	return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
}

export async function checkForUpdate(): Promise<void> {
	// The browser UI has no app to update.
	if (busy || !isTauri) return;
	busy = true;
	let downloading: number | null = null;
	try {
		const info = await call<UpdateInfo | null>('app_update_check').catch(() => null);
		if (!info || info.version === downloaded) return;
		const then = isDesktop
			? 'Tasks will restart into it.'
			: "When it's done, tap the download's notification to install it. If Play Protect warns, tap More details, then Install anyway.";
		const yes = await confirmDialog(
			`Version ${info.version} is on the server (this is ${info.current}). Download it (${megabytes(info.size)})? ${then}`,
			{ title: 'Update available', confirmLabel: 'Update', cancelLabel: 'Later', danger: false },
		);
		if (!yes) return;
		if (isDesktop) {
			downloading = toast.info('Downloading the update…', 15 * 60_000);
			await call('app_update_install');
		} else {
			await call('app_update_install');
			downloaded = info.version;
			toast.info('Downloading the update. Tap its notification when it finishes.', 8000);
		}
	} catch (e) {
		toast.error(`Couldn't update: ${errorDetail(e)}`, 8000);
	} finally {
		if (downloading !== null) toast.dismiss(downloading);
		busy = false;
	}
}
