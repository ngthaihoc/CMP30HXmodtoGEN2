export namespace hxcore {
	export class CollectorExecResult {
	    action: string;
	    status: string;
	    report_id?: string;
	    issue_url?: string;
	    zip_path?: string;
	    zip_ok: boolean;
	    zip_error?: string;
	    json_path?: string;
	    summary_path?: string;
	    manifest_path?: string;
	    pending_path?: string;
	    saved_files?: string[];
	    error?: string;
	    static createFrom(source: any = {}) {
	        return new CollectorExecResult(source);
	    }
	    constructor(source: any = {}) {
	        if ('string' === typeof source) source = JSON.parse(source);
	        this.action = source["action"];
	        this.status = source["status"];
	        this.report_id = source["report_id"];
	        this.issue_url = source["issue_url"];
	        this.zip_path = source["zip_path"];
	        this.zip_ok = source["zip_ok"];
	        this.zip_error = source["zip_error"];
	        this.json_path = source["json_path"];
	        this.summary_path = source["summary_path"];
	        this.manifest_path = source["manifest_path"];
	        this.pending_path = source["pending_path"];
	        this.saved_files = source["saved_files"];
	        this.error = source["error"];
	    }
	}
	export class ComputeReport {
	    Status: string;
	    Unlocked: boolean;
	    SS0: number;
	    SS1: number;
	    BAR0: number;
	    Boot0: number;
	    Verdict: string;
	    static createFrom(source: any = {}) {
	        return new ComputeReport(source);
	    }
	    constructor(source: any = {}) {
	        if ('string' === typeof source) source = JSON.parse(source);
	        this.Status = source["Status"];
	        this.Unlocked = source["Unlocked"];
	        this.SS0 = source["SS0"];
	        this.SS1 = source["SS1"];
	        this.BAR0 = source["BAR0"];
	        this.Boot0 = source["Boot0"];
	        this.Verdict = source["Verdict"];
	    }
	}
	export class FailurePromptText {
	    lang: string;
	    title: string;
	    summary: string;
	    body: string;
	    disclosure: string;
	    sendLabel: string;
	    saveLabel: string;
	    skipLabel: string;
	    retryLabel: string;
	    openFolderLabel: string;
	    static createFrom(source: any = {}) {
	        return new FailurePromptText(source);
	    }
	    constructor(source: any = {}) {
	        if ('string' === typeof source) source = JSON.parse(source);
	        this.lang = source["lang"];
	        this.title = source["title"];
	        this.summary = source["summary"];
	        this.body = source["body"];
	        this.disclosure = source["disclosure"];
	        this.sendLabel = source["sendLabel"];
	        this.saveLabel = source["saveLabel"];
	        this.skipLabel = source["skipLabel"];
	        this.retryLabel = source["retryLabel"];
	        this.openFolderLabel = source["openFolderLabel"];
	    }
	}

}

export namespace main {
	export class EnvCheckItem {
	    name: string;
	    ok: boolean;
	    note: string;
	    static createFrom(source: any = {}) {
	        return new EnvCheckItem(source);
	    }
	    constructor(source: any = {}) {
	        if ('string' === typeof source) source = JSON.parse(source);
	        this.name = source["name"];
	        this.ok = source["ok"];
	        this.note = source["note"];
	    }
	}
	export class EnvironmentReport {
	    gpuDetected: boolean;
	    gpuName: string;
	    pciBusId: string;
	    detectedModel: string;
	    deviceId: number;
	    is30HX: boolean;
	    is40HX: boolean;
	    gspActive: boolean;
	    isGen2: boolean;
	    driverStrategy: number;
	    autoHard: boolean;
	    retryCount: number;
	    retryInterval: number;
	    items: EnvCheckItem[];
	    recommendations: Record<string, boolean>;
	    compute?: hxcore.ComputeReport;
	    static createFrom(source: any = {}) {
	        return new EnvironmentReport(source);
	    }
	    constructor(source: any = {}) {
	        if ('string' === typeof source) source = JSON.parse(source);
	        this.gpuDetected = source["gpuDetected"];
	        this.gpuName = source["gpuName"];
	        this.pciBusId = source["pciBusId"];
	        this.detectedModel = source["detectedModel"];
	        this.deviceId = source["deviceId"];
	        this.is30HX = source["is30HX"];
	        this.is40HX = source["is40HX"];
	        this.gspActive = source["gspActive"];
	        this.isGen2 = source["isGen2"];
	        this.driverStrategy = source["driverStrategy"];
	        this.autoHard = source["autoHard"];
	        this.retryCount = source["retryCount"];
	        this.retryInterval = source["retryInterval"];
	        this.items = this.convertValues(source["items"], EnvCheckItem);
	        this.recommendations = source["recommendations"];
	        this.compute = this.convertValues(source["compute"], hxcore.ComputeReport);
	    }
		convertValues(a: any, classs: any, asMap: boolean = false): any {
		    if (!a) {
		        return a;
		    }
		    if (a.slice && a.map) {
		        return (a as any[]).map(elem => this.convertValues(elem, classs));
		    } else if ("object" === typeof a) {
		        if (asMap) {
		            for (const key of Object.keys(a)) {
		                a[key] = new classs(a[key]);
		            }
		            return a;
		        }
		        return new classs(a);
		    }
		    return a;
		}
	}
	export class FailurePromptPayload {
	    sessionId: string;
	    toolName: string;
	    toolVersion: string;
	    runMode: string;
	    failedStep: string;
	    statusCode: string;
	    errorCode: string;
	    rawError: string;
	    defaultLang: string;
	    texts: Record<string, hxcore.FailurePromptText>;
	    static createFrom(source: any = {}) {
	        return new FailurePromptPayload(source);
	    }
	    constructor(source: any = {}) {
	        if ('string' === typeof source) source = JSON.parse(source);
	        this.sessionId = source["sessionId"];
	        this.toolName = source["toolName"];
	        this.toolVersion = source["toolVersion"];
	        this.runMode = source["runMode"];
	        this.failedStep = source["failedStep"];
	        this.statusCode = source["statusCode"];
	        this.errorCode = source["errorCode"];
	        this.rawError = source["rawError"];
	        this.defaultLang = source["defaultLang"];
	        this.texts = this.convertValues(source["texts"], hxcore.FailurePromptText, true);
	    }
		convertValues(a: any, classs: any, asMap: boolean = false): any {
		    if (!a) {
		        return a;
		    }
		    if (a.slice && a.map) {
		        return (a as any[]).map(elem => this.convertValues(elem, classs));
		    } else if ("object" === typeof a) {
		        if (asMap) {
		            for (const key of Object.keys(a)) {
		                a[key] = new classs(a[key]);
		            }
		            return a;
		        }
		        return new classs(a);
		    }
		    return a;
		}
	}
	export class HVCIReport {
	    enabled: boolean;
	    statusText: string;
	    guideText: string;
	    canAutoTurn: boolean;
	    static createFrom(source: any = {}) {
	        return new HVCIReport(source);
	    }
	    constructor(source: any = {}) {
	        if ('string' === typeof source) source = JSON.parse(source);
	        this.enabled = source["enabled"];
	        this.statusText = source["statusText"];
	        this.guideText = source["guideText"];
	        this.canAutoTurn = source["canAutoTurn"];
	    }
	}
	export class PolicyConfig {
	    strategy: number;
	    retryCount: number;
	    retryInterval: number;
	    autoHard: number;
	    static createFrom(source: any = {}) {
	        return new PolicyConfig(source);
	    }
	    constructor(source: any = {}) {
	        if ('string' === typeof source) source = JSON.parse(source);
	        this.strategy = source["strategy"];
	        this.retryCount = source["retryCount"];
	        this.retryInterval = source["retryInterval"];
	        this.autoHard = source["autoHard"];
	    }
	}
	export class RiotStatusReport {
	    model: string;
	    isWin11: boolean;
	    secureBootOn: boolean;
	    canPlayLeagueOfLegends: boolean;
	    canPlayValorant: boolean;
	    needsEFISigning: boolean;
	    hasTensorCore: boolean;
	    osDesc: string;
	    secureBootDesc: string;
	    gpuDesc: string;
	    lolDesc: string;
	    valorantDesc: string;
	    recommendation: string;
	    displayHostDesc: string;
	    static createFrom(source: any = {}) {
	        return new RiotStatusReport(source);
	    }
	    constructor(source: any = {}) {
	        if ('string' === typeof source) source = JSON.parse(source);
	        this.model = source["model"];
	        this.isWin11 = source["isWin11"];
	        this.secureBootOn = source["secureBootOn"];
	        this.canPlayLeagueOfLegends = source["canPlayLeagueOfLegends"];
	        this.canPlayValorant = source["canPlayValorant"];
	        this.needsEFISigning = source["needsEFISigning"];
	        this.hasTensorCore = source["hasTensorCore"];
	        this.osDesc = source["osDesc"];
	        this.secureBootDesc = source["secureBootDesc"];
	        this.gpuDesc = source["gpuDesc"];
	        this.lolDesc = source["lolDesc"];
	        this.valorantDesc = source["valorantDesc"];
	        this.recommendation = source["recommendation"];
	        this.displayHostDesc = source["displayHostDesc"];
	    }
	}
	export class SubtoolResult {
	    success: boolean;
	    message: string;
	    attempted?: boolean;
	    error?: string;
	    pendingReboot?: boolean;
	    verified?: boolean;
	    rollbackAttempted?: boolean;
	    rollbackSucceeded?: boolean;
	    rollbackError?: string;
	    static createFrom(source: any = {}) {
	        return new SubtoolResult(source);
	    }
	    constructor(source: any = {}) {
	        if ('string' === typeof source) source = JSON.parse(source);
	        this.success = source["success"];
	        this.message = source["message"];
	        this.attempted = source["attempted"];
	        this.error = source["error"];
	        this.pendingReboot = source["pendingReboot"];
	        this.verified = source["verified"];
	        this.rollbackAttempted = source["rollbackAttempted"];
	        this.rollbackSucceeded = source["rollbackSucceeded"];
	        this.rollbackError = source["rollbackError"];
	    }
	}
	export class UninstallResult {
	    success: boolean;
	    message: string;
	    static createFrom(source: any = {}) {
	        return new UninstallResult(source);
	    }
	    constructor(source: any = {}) {
	        if ('string' === typeof source) source = JSON.parse(source);
	        this.success = source["success"];
	        this.message = source["message"];
	    }
	}
	export class UnlockResult {
	    success: boolean;
	    speed: number;
	    width: number;
	    message: string;
	    sessionId?: string;
	    failedStep?: string;
	    statusCode?: string;
	    errorCode?: string;
	    canRetryXP3G?: boolean;
	    static createFrom(source: any = {}) {
	        return new UnlockResult(source);
	    }
	    constructor(source: any = {}) {
	        if ('string' === typeof source) source = JSON.parse(source);
	        this.success = source["success"];
	        this.speed = source["speed"];
	        this.width = source["width"];
	        this.message = source["message"];
	        this.sessionId = source["sessionId"];
	        this.failedStep = source["failedStep"];
	        this.statusCode = source["statusCode"];
	        this.errorCode = source["errorCode"];
	        this.canRetryXP3G = source["canRetryXP3G"];
	    }
	}
	export class UpdateCheckResult {
	    currentVersion: string;
	    available: boolean;
	    latestVersion?: string;
	    isPrerelease?: boolean;
	    static createFrom(source: any = {}) {
	        return new UpdateCheckResult(source);
	    }
	    constructor(source: any = {}) {
	        if ('string' === typeof source) source = JSON.parse(source);
	        this.currentVersion = source["currentVersion"];
	        this.available = source["available"];
	        this.latestVersion = source["latestVersion"];
	        this.isPrerelease = source["isPrerelease"];
	    }
	}

}

