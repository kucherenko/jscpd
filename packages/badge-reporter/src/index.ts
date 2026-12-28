import {IClone, IOptions, IStatistic} from '@jscpd/core';
import type {IReporter} from "@jscpd/finder";
// A relative path, so the build puts this one function into the bundle and the
// package does not depend on the whole of `@jscpd/finder`.
import {replaceFileSync} from "../../finder/src/utils/replace-file";
import {badgen} from "badgen";
import {join} from 'path';
import {ensureDirSync} from "fs-extra";
import {green, yellow} from "colors/safe";

export default class BadgeReporter implements IReporter {
  constructor(private options: IOptions) {
  }

  // @ts-ignore
  public report(clones: IClone[], statistic: IStatistic): void {
    const badgeOptions = this.options.reportersOptions ? this.options.reportersOptions.badge || {} : {};
    if (this.options.output) {
      const badge = badgen({
        color: this.getColor(statistic),
        status: this.getStatus(statistic),
        subject: 'Copy/Paste',
        ...badgeOptions
      });
      const path = badgeOptions.path ? badgeOptions.path : join(this.options.output, 'jscpd-badge.svg');
      // The path comes from the config file of the scanned repository, and so
      // does the text of the badge: together they could write a shell or git file.
      if (!/\.svg$/i.test(path)) {
        console.log(yellow(`warning: badge not saved, its path must end in .svg: ${path}`));
        return;
      }
      ensureDirSync(this.options.output);
      replaceFileSync(path, badge);
      console.log(green(`Badge saved to ${path}`));
    }
  }

  public getStatus(statistic: IStatistic): string {
    return statistic ? statistic.total.percentage + '%' : 'N/A'
  }

  public getColor(statistic: IStatistic): string {
    if (this.options.threshold === undefined) {
      return 'grey';
    }
    return statistic.total.percentage < this.options.threshold ? 'green' : 'red';
  }
}
