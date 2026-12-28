import {IReporter} from '..';
import {getOption, IClone, IOptions, IStatistic} from "@jscpd/core";
import {ensureDirSync} from "fs-extra";
import {replaceFileSync} from "../utils/replace-file";
import {green} from "colors/safe";
import {join} from "path";
import {convertStatisticToArray} from "../utils/reports";

export class CSVReporter implements IReporter {

  constructor(private options: IOptions) {
  }

  // @ts-ignore
  report(clones: IClone[], statistic: IStatistic | undefined): void {
    const report = [
      ['Format', 'Files analyzed', 'Total lines', 'Total tokens', 'Clones found', 'Duplicated lines', 'Duplicated tokens'],
      ...Object.keys((statistic as any).formats).map((format: string) => convertStatisticToArray(format, (statistic as any).formats[format].total)),
      convertStatisticToArray('Total:', (statistic as any).total)
    ].map((arr) => arr.join(',')).join('\n');

    ensureDirSync(getOption('output', this.options));
    replaceFileSync(getOption('output', this.options) + '/jscpd-report.csv', report);
    console.log(green(`CSV report saved to ${join(this.options?.output as string, 'jscpd-report.csv')}`));
  }


}
